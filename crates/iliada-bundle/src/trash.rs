//! The person's Trash (the freedesktop Trash, which Files shows).
//!
//! An item goes to `files/`, and `info/<name>.trashinfo` says where it came
//! from and when, so Files can put it back. Apps leave Applications this
//! way, and their data follows (see `iliada-appd`).

use std::io;
use std::path::{Path, PathBuf};
use std::{env, fs};

/// This person's Trash: `$XDG_DATA_HOME/Trash`, or `~/.local/share/Trash`.
pub fn home_trash() -> Option<PathBuf> {
    let data = env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| {
        env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute()).map(|h| h.join(".local/share"))
    })?;
    Some(data.join("Trash"))
}

/// Move `item` into `trash`, recording where it was. Returns where it went.
/// `item` must be on the same disk as the Trash.
pub fn move_to_trash(trash: &Path, item: &Path) -> io::Result<PathBuf> {
    let (files, info) = (trash.join("files"), trash.join("info"));
    fs::create_dir_all(&files)?;
    fs::create_dir_all(&info)?;
    let name = item
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no name"))?
        .to_string_lossy()
        .into_owned();
    let dest = unused(&files, &name, |p| {
        p.exists() || info.join(format!("{}.trashinfo", p.file_name().unwrap_or_default().to_string_lossy())).exists()
    });
    let file_name = dest.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let info_file = info.join(format!("{file_name}.trashinfo"));
    let text = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        percent_encode(&item.to_string_lossy()),
        deletion_date(chrono::Local::now().naive_local())
    );
    fs::write(&info_file, text)?;
    if let Err(e) = fs::rename(item, &dest) {
        let _ = fs::remove_file(&info_file);
        return Err(e);
    }
    Ok(dest)
}

/// `dir/name`, or `dir/name 2`, `dir/name 3`… whichever is free.
pub fn unused(dir: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let mut path = dir.join(name);
    let mut n = 2;
    while taken(&path) {
        path = dir.join(format!("{name} {n}"));
        n += 1;
    }
    path
}

/// Percent-encode a path for a `.trashinfo` file (RFC 2396, `/` kept).
pub fn percent_encode(path: &str) -> String {
    let mut out = String::new();
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(b) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `YYYY-MM-DDThh:mm:ss`, in local time as the Trash expects (Files shows
/// it as when the item was deleted).
fn deletion_date(t: chrono::NaiveDateTime) -> String {
    t.format("%Y-%m-%dT%H:%M:%S").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_paths_are_written_as_the_trash_expects() {
        let t = chrono::NaiveDate::from_ymd_opt(2025, 12, 8).unwrap().and_hms_opt(13, 20, 0).unwrap();
        assert_eq!(deletion_date(t), "2025-12-08T13:20:00");
        let p = "/home/a/.local/share/iliada/removed/Δεδομένα Krita";
        assert_eq!(percent_decode(&percent_encode(p)), p);
        assert!(!percent_encode(p).contains(' '));
    }

    #[test]
    fn an_item_goes_to_the_trash_with_where_it_came_from() {
        let dir = tempfile::tempdir().unwrap();
        let trash = dir.path().join("Trash");
        for _ in 0..2 {
            let app = dir.path().join("Text Editor.app");
            fs::create_dir_all(app.join("Contents")).unwrap();
            move_to_trash(&trash, &app).unwrap();
            assert!(!app.exists());
        }
        assert!(trash.join("files/Text Editor.app/Contents").is_dir());
        assert!(trash.join("files/Text Editor.app 2/Contents").is_dir());
        let info = fs::read_to_string(trash.join("info/Text Editor.app 2.trashinfo")).unwrap();
        let path = percent_encode(&dir.path().join("Text Editor.app").to_string_lossy());
        assert!(info.starts_with(&format!("[Trash Info]\nPath={path}\nDeletionDate=")), "{info}");
    }
}
