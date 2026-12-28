//! Where the disk space goes, in the words people use: their folders, the
//! apps, the Trash and caches, and the system. One walk of the home folder
//! and of Applications; the system's share is what is left, so the system
//! folders are never walked (on a spinning disk that took minutes).

use std::os::unix::fs::MetadataExt;
use std::path::Path;

use anyhow::{Context, Result};
use serde_json::{Value, json};

/// Space a folder takes on its disk (blocks, not apparent sizes), without
/// following links or crossing into other disks mounted inside it.
pub fn size(path: &Path) -> u64 {
    let Ok(top) = std::fs::symlink_metadata(path) else { return 0 };
    let dev = top.dev();
    let mut total = top.blocks() * 512;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.dev() != dev {
                continue;
            }
            total += m.blocks() * 512;
            if m.is_dir() {
                stack.push(e.path());
            }
        }
    }
    total
}

/// The disk holding `path`: (total, used, free) in bytes, from `df`.
fn disk(path: &Path) -> Result<(u64, u64, u64)> {
    let out = std::process::Command::new("df").args(["-B1", "--output=size,used,avail"]).arg(path).output()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let nums: Vec<u64> = text.lines().nth(1).unwrap_or("").split_whitespace().filter_map(|n| n.parse().ok()).collect();
    match nums[..] {
        [total, used, free] => Ok((total, used, free)),
        _ => anyhow::bail!("df gave no sizes for {}", path.display()),
    }
}

fn gb(bytes: u64) -> f64 {
    (bytes as f64 / 1e9 * 10.0).round() / 10.0
}

/// Only what is free and how much there is, which takes no walk.
pub fn left(home: &Path) -> Result<Value> {
    let (total, _, free) = disk(home).context("could not read the disk's size")?;
    Ok(json!({ "total_gb": gb(total), "free_gb": gb(free) }))
}

/// The largest of `items` (name, bytes), at most `n`, as name and GB.
fn largest(mut items: Vec<(String, u64)>, n: usize) -> Value {
    items.sort_by_key(|i| std::cmp::Reverse(i.1));
    items.into_iter().take(n).filter(|(_, b)| *b > 0).map(|(name, b)| json!({ "name": name, "gb": gb(b) })).collect()
}

/// The report the assistant reads: sizes in GB.
pub fn report(home: &Path, apps: &Path) -> Result<Value> {
    let (total, used, free) = disk(home).context("could not read the disk's size")?;
    let same_disk = |p: &Path| {
        let dev = |p: &Path| std::fs::metadata(p).map(|m| m.dev()).ok();
        dev(p).is_some() && dev(p) == dev(home)
    };

    let (mut folders, mut loose, mut hidden) = (Vec::new(), 0, 0);
    for e in std::fs::read_dir(home).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let bytes = size(&e.path());
        if name.starts_with('.') {
            hidden += bytes;
        } else if e.file_type().is_ok_and(|t| t.is_dir()) {
            folders.push((name, bytes));
        } else {
            loose += bytes;
        }
    }
    let trash = size(&home.join(".local/share/Trash"));
    let caches = size(&home.join(".cache"));
    let home_total = folders.iter().map(|f| f.1).sum::<u64>() + loose + hidden;

    let mut app_list = Vec::new();
    for e in std::fs::read_dir(apps).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !name.starts_with('.') {
            app_list.push((name.trim_end_matches(".app").to_owned(), size(&e.path())));
        }
    }
    let apps_total: u64 = app_list.iter().map(|a| a.1).sum();
    let apps_here = if same_disk(apps) { apps_total } else { 0 };

    Ok(json!({
        "disk": { "total_gb": gb(total), "used_gb": gb(used), "free_gb": gb(free) },
        "your_folders": largest(folders, 10),
        "other_files_in_home_gb": gb(loose),
        "trash_gb": gb(trash),
        "caches_gb": gb(caches),
        "app_settings_and_data_gb": gb(hidden.saturating_sub(trash + caches)),
        "apps_from_agora": { "total_gb": gb(apps_total), "largest": largest(app_list, 5) },
        // Iliada itself, its earlier versions kept to go back to, and
        // command-line tools: everything not counted above.
        "system_gb": gb(used.saturating_sub(home_total + apps_here)),
        "say_it_like_this": "Name places as people know them (Downloads, Trash, apps, the system), never as paths. Emptying the Trash and clearing caches are safe; the system part is Iliada itself.",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_count_files_inside_folders() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("a/b")).unwrap();
        std::fs::write(d.path().join("a/b/big"), vec![1u8; 200_000]).unwrap();
        assert!(size(d.path()) >= 200_000);
        assert!(size(&d.path().join("a")) >= 200_000);
        assert_eq!(size(&d.path().join("missing")), 0);
    }

    #[test]
    fn a_home_folder_is_reported_in_its_parts() {
        let home = tempfile::tempdir().unwrap();
        let apps = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join("Downloads")).unwrap();
        std::fs::write(home.path().join("Downloads/film.mkv"), vec![1u8; 300_000]).unwrap();
        std::fs::create_dir_all(home.path().join(".local/share/Trash/files")).unwrap();
        std::fs::create_dir_all(apps.path().join("VLC.app")).unwrap();
        let r = report(home.path(), apps.path()).unwrap();
        assert_eq!(r["your_folders"][0]["name"], "Downloads");
        assert!(r["disk"]["total_gb"].as_f64().unwrap() > 0.0);
        assert!(r["apps_from_agora"]["largest"].as_array().unwrap().iter().all(|a| a["name"] != "VLC.app"));
    }

    #[test]
    fn sizes_read_in_tenths_of_a_gigabyte() {
        assert_eq!(gb(16_400_000_000), 16.4);
        assert_eq!(gb(0), 0.0);
    }
}
