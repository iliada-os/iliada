//! `iliada-control files <what> …`: what Homer can do in Files and Text
//! Editor without their windows (nix/intents). Finds, lists and reads at
//! once, where reading the screen took seconds and saw one page.
//!
//! Only the person's own files: inside the home folder, and nothing hidden
//! (keys, passwords and settings live in names that start with a dot).
//! Nothing is ever written over or lost: a name that is taken is refused,
//! and what goes, goes to the Trash.

use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use iliada_bundle::trash::move_to_trash;

/// The most names one answer holds.
pub(crate) const NAMES: usize = 60;
/// The most of a file that is read at a time, in characters.
const PAGE: usize = 12_000;
/// Larger files are not read at all.
const READABLE: u64 = 20 * 1024 * 1024;
/// Finding stops here: some home folders are huge, and disks slow.
const PATIENCE: Duration = Duration::from_secs(8);

#[derive(Debug)]
pub struct Files {
    home: PathBuf,
    trash: PathBuf,
}

impl Files {
    pub fn new(home: &Path, trash: &Path) -> Result<Self> {
        Ok(Self { home: home.canonicalize().context("no home folder")?, trash: trash.to_path_buf() })
    }

    pub fn run(&self, args: &[String]) -> Result<String> {
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        match words.as_slice() {
            ["find", words] => self.find(words),
            ["list", folder] => self.list(folder),
            ["read", file] => self.read(file, 1),
            ["read", file, page] => self.read(file, page.parse().context("page must be a number")?),
            ["new-folder", folder] => self.new_folder(folder),
            ["move", from, to] => self.transfer(from, to, false),
            ["copy", from, to] => self.transfer(from, to, true),
            ["trash", what] => self.trash(what),
            ["write", file, text] => self.write(file, text),
            ["append", file, text] => self.append(file, text),
            _ => bail!(
                "usage: iliada-control files find <words> | list <folder> | read <file> [page] | new-folder <folder> \
                 | move <from> <to> | copy <from> <to> | trash <file> | write <file> <text> | append <file> <text>"
            ),
        }
    }

    /// `~/x`, `x` and `/home/me/x` alike.
    fn full(&self, path: &str) -> PathBuf {
        match path.strip_prefix("~/") {
            Some(rest) => self.home.join(rest),
            None if path == "~" => self.home.clone(),
            None => self.home.join(path),
        }
    }

    /// Inside the home folder with nothing hidden on the way. `path` has no
    /// links or `..` left in it.
    fn allowed(&self, path: &Path) -> Result<()> {
        let inside = path.strip_prefix(&self.home).ok().context("only files in the home folder")?;
        let plain = |c: Component| matches!(c, Component::Normal(n) if !n.to_string_lossy().starts_with('.'));
        ensure!(inside.components().all(plain), "hidden files are settings and keys: they are left alone");
        Ok(())
    }

    /// Something that is there, with links followed before the check.
    pub(crate) fn there(&self, path: &str) -> Result<PathBuf> {
        let full = self.full(path);
        let real = full.canonicalize().with_context(|| format!("{path} is not there"))?;
        self.allowed(&real)?;
        Ok(real)
    }

    /// Something about to be made, in a folder that is there.
    fn new_name(&self, path: &str) -> Result<PathBuf> {
        let full = self.full(path);
        let name = full.file_name().context("it needs a name")?;
        let folder = full.parent().context("it needs a folder")?;
        let real = folder.canonicalize().with_context(|| format!("there is no folder {}", self.short(folder)))?;
        let to = real.join(name);
        self.allowed(&to)?;
        ensure!(to.symlink_metadata().is_err(), "{} is there already", self.short(&to));
        Ok(to)
    }

    pub(crate) fn short(&self, path: &Path) -> String {
        match path.strip_prefix(&self.home) {
            Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => path.display().to_string(),
        }
    }

    /// Every file and folder of the person's own, with its name and whether
    /// it is a folder. `false`: there are so many that it stopped early.
    pub(crate) fn walk(&self, mut each: impl FnMut(&Path, &str, bool)) -> bool {
        let started = Instant::now();
        let mut folders = std::collections::VecDeque::from([self.home.clone()]);
        while let Some(folder) = folders.pop_front() {
            if started.elapsed() > PATIENCE {
                return false;
            }
            for e in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                // Links are not followed: they may lead out, or in circles.
                let Ok(kind) = e.file_type() else { continue };
                if name.starts_with('.') || kind.is_symlink() {
                    continue;
                }
                each(&e.path(), &name, kind.is_dir());
                if kind.is_dir() && name != "node_modules" {
                    folders.push_back(e.path());
                }
            }
        }
        true
    }

    fn find(&self, words: &str) -> Result<String> {
        let words: Vec<String> = words.split_whitespace().map(fold).collect();
        ensure!(!words.is_empty(), "say part of the name");
        let mut found: Vec<(std::time::SystemTime, PathBuf, bool)> = Vec::new();
        let all = self.walk(|path, name, dir| {
            let folded = fold(name);
            if words.iter().all(|w| folded.contains(w.as_str())) {
                let changed = path.symlink_metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                found.push((changed, path.to_path_buf(), dir));
            }
        });
        found.sort_by_key(|f| std::cmp::Reverse(f.0));
        let total = found.len();
        let mut out: Vec<String> = found.iter().take(NAMES).map(|(_, p, dir)| self.line(p, *dir)).collect();
        if total > NAMES {
            out.push(format!("({total} in all, the newest shown: add a word)"));
        }
        if !all {
            out.push("(not every folder was looked through: there are very many)".into());
        }
        Ok(if out.is_empty() { "Nothing has a name like that.".into() } else { out.join("\n") })
    }

    fn line(&self, path: &Path, dir: bool) -> String {
        if dir { format!("{}/", self.short(path)) } else { self.short(path) }
    }

    fn list(&self, folder: &str) -> Result<String> {
        let dir = self.there(folder)?;
        ensure!(dir.is_dir(), "{folder} is not a folder");
        let mut names: Vec<(bool, String, u64)> = std::fs::read_dir(&dir)?
            .flatten()
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .map(|e| {
                let m = e.path().metadata().ok();
                let is_dir = m.as_ref().is_some_and(|m| m.is_dir());
                (!is_dir, e.file_name().to_string_lossy().into_owned(), m.map_or(0, |m| m.len()))
            })
            .collect();
        names.sort_by_key(|(file, name, _)| (*file, name.to_lowercase()));
        let total = names.len();
        let mut out = vec![format!("{} ({total})", self.short(&dir))];
        for (file, name, size) in names.into_iter().take(NAMES * 3) {
            out.push(if file { format!("{name}  {}", human(size)) } else { format!("{name}/") });
        }
        if total > NAMES * 3 {
            out.push(format!("({} more)", total - NAMES * 3));
        }
        Ok(out.join("\n"))
    }

    /// All of a text file.
    pub(crate) fn text(&self, file: &str) -> Result<String> {
        let path = self.there(file)?;
        let meta = path.metadata()?;
        ensure!(meta.is_file(), "{file} is not a file");
        ensure!(meta.len() <= READABLE, "{file} is too large to read ({})", human(meta.len()));
        let bytes = std::fs::read(&path)?;
        ensure!(!bytes.contains(&0), "{file} is not text: open it in its app instead");
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn read(&self, file: &str, page: usize) -> Result<String> {
        let path = self.there(file)?;
        let text = self.text(file)?;
        let total = text.chars().count();
        let pages = total.div_ceil(PAGE).max(1);
        ensure!((1..=pages).contains(&page), "it has {pages} pages");
        let part: String = text.chars().skip((page - 1) * PAGE).take(PAGE).collect();
        let place = if pages > 1 { format!(" (page {page} of {pages})") } else { String::new() };
        Ok(format!("{}{place}\n{part}", self.short(&path)))
    }

    fn new_folder(&self, folder: &str) -> Result<String> {
        let to = self.new_name(folder)?;
        std::fs::create_dir(&to)?;
        Ok(format!("Made {}", self.short(&to)))
    }

    /// Into a folder that is there, or to a new name.
    fn transfer(&self, from: &str, to: &str, copy: bool) -> Result<String> {
        let from = self.there(from)?;
        ensure!(from != self.home, "not the whole home folder");
        let name = from.file_name().context("it needs a name")?.to_string_lossy().into_owned();
        let to = if self.full(to).is_dir() {
            self.new_name(&self.full(to).join(name).display().to_string())
        } else {
            self.new_name(to)
        }?;
        ensure!(!to.starts_with(&from), "a folder cannot go into itself");
        if copy {
            copy_all(&from, &to)?;
        } else if std::fs::rename(&from, &to).is_err() {
            // Another disk: a copy first, and only then the old one goes.
            copy_all(&from, &to)?;
            move_to_trash(&self.trash, &from)?;
        }
        Ok(format!("{} is now {}", if copy { "The copy" } else { "It" }, self.short(&to)))
    }

    fn trash(&self, what: &str) -> Result<String> {
        let full = self.full(what);
        // The link itself, not what it leads to.
        let real = full
            .parent()
            .and_then(|p| p.canonicalize().ok())
            .zip(full.file_name())
            .map(|(p, n)| p.join(n))
            .with_context(|| format!("{what} is not there"))?;
        ensure!(real.symlink_metadata().is_ok(), "{what} is not there");
        self.allowed(&real)?;
        let depth = real.strip_prefix(&self.home).map_or(0, |r| r.components().count());
        ensure!(depth > 0, "not the whole home folder");
        move_to_trash(&self.trash, &real)?;
        Ok(format!("{} is in the Trash", self.short(&real)))
    }

    /// A new text file. One that is there goes to the Trash first, so the
    /// old text can always be had back.
    fn write(&self, file: &str, text: &str) -> Result<String> {
        let mut kept = "";
        if self.full(file).symlink_metadata().is_ok() {
            let old = self.there(file)?;
            ensure!(old.is_file(), "{file} is not a file");
            move_to_trash(&self.trash, &old)?;
            kept = " The version before is in the Trash.";
        }
        let to = self.new_name(file)?;
        use std::io::Write;
        std::fs::OpenOptions::new().write(true).create_new(true).open(&to)?.write_all(ended(text).as_bytes())?;
        Ok(format!("Saved {}.{kept}", self.short(&to)))
    }

    fn append(&self, file: &str, text: &str) -> Result<String> {
        let path = self.there(file)?;
        let old = std::fs::read(&path)?;
        ensure!(!old.contains(&0), "{file} is not text");
        let gap = if old.is_empty() || old.ends_with(b"\n") { "" } else { "\n" };
        use std::io::Write;
        std::fs::OpenOptions::new().append(true).open(&path)?.write_all(format!("{gap}{}", ended(text)).as_bytes())?;
        Ok(format!("Added to {}", self.short(&path)))
    }
}

fn ended(text: &str) -> String {
    if text.ends_with('\n') { text.to_owned() } else { format!("{text}\n") }
}

fn copy_all(from: &Path, to: &Path) -> Result<()> {
    let kind = from.symlink_metadata()?.file_type();
    if kind.is_dir() {
        std::fs::create_dir(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_all(&e.path(), &to.join(e.file_name()))?;
        }
    } else if kind.is_symlink() {
        std::os::unix::fs::symlink(std::fs::read_link(from)?, to)?;
    } else {
        std::fs::copy(from, to)?;
    }
    Ok(())
}

/// For comparing names: small letters, no Greek accents ("Τιμολόγιο" is
/// found by "τιμολογιο").
pub(crate) fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'ά' => 'α',
            'έ' => 'ε',
            'ή' => 'η',
            'ί' | 'ϊ' | 'ΐ' => 'ι',
            'ό' => 'ο',
            'ύ' | 'ϋ' | 'ΰ' => 'υ',
            'ώ' => 'ω',
            'ς' => 'σ',
            c => c,
        })
        .collect()
}

fn human(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{} KB", bytes / 1_000),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Home(tempfile::TempDir, Files);

    fn home() -> Home {
        let t = tempfile::tempdir().unwrap();
        for d in ["Documents/Trips", ".ssh"] {
            std::fs::create_dir_all(t.path().join(d)).unwrap();
        }
        std::fs::write(t.path().join("Documents/Τιμολόγιο Μάρτιος.txt"), "42 euro\n").unwrap();
        std::fs::write(t.path().join(".ssh/id"), "secret").unwrap();
        let f = Files::new(t.path(), &t.path().join(".local/share/Trash")).unwrap();
        Home(t, f)
    }

    impl Home {
        fn go(&self, args: &[&str]) -> Result<String> {
            self.1.run(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
        }
        fn there(&self, p: &str) -> bool {
            self.0.path().join(p).exists()
        }
    }

    #[test]
    fn finds_lists_and_reads() {
        let h = home();
        assert_eq!(h.go(&["find", "μαρτιος τιμολογιο"]).unwrap(), "~/Documents/Τιμολόγιο Μάρτιος.txt");
        assert_eq!(h.go(&["find", "trips"]).unwrap(), "~/Documents/Trips/");
        assert_eq!(h.go(&["find", "id"]).unwrap(), "Nothing has a name like that.");
        let l = h.go(&["list", "~/Documents"]).unwrap();
        assert_eq!(l, "~/Documents (2)\nTrips/\nΤιμολόγιο Μάρτιος.txt  8 bytes");
        assert!(!h.go(&["list", "~"]).unwrap().contains(".ssh"));
        assert!(h.go(&["read", "Documents/Τιμολόγιο Μάρτιος.txt"]).unwrap().ends_with("42 euro\n"));
    }

    #[test]
    fn long_files_come_in_pages() {
        let h = home();
        std::fs::write(h.0.path().join("long.txt"), "ω".repeat(PAGE + 5)).unwrap();
        assert!(h.go(&["read", "long.txt"]).unwrap().starts_with("~/long.txt (page 1 of 2)"));
        assert!(h.go(&["read", "long.txt", "2"]).unwrap().ends_with("\nωωωωω"));
        assert!(h.go(&["read", "long.txt", "3"]).is_err());
        std::fs::write(h.0.path().join("photo"), [1u8, 0, 2]).unwrap();
        assert!(h.go(&["read", "photo"]).is_err());
    }

    /// Whatever way it is written, and whatever is asked.
    #[test]
    fn hidden_files_and_other_places_are_out_of_reach() {
        let h = home();
        let out = tempfile::tempdir().unwrap();
        std::fs::write(out.path().join("x"), "x").unwrap();
        std::os::unix::fs::symlink(h.0.path().join(".ssh"), h.0.path().join("keys")).unwrap();
        std::os::unix::fs::symlink(out.path(), h.0.path().join("away")).unwrap();
        for p in [".ssh/id", "~/.ssh/id", "keys/id", "Documents/../.ssh/id", "away/x", "/etc/passwd", "../x"] {
            for what in [
                vec!["read", p],
                vec!["trash", p],
                vec!["append", p, "x"],
                vec!["write", p, "x"],
                vec!["move", p, "Documents"],
                vec!["copy", p, "Documents"],
            ] {
                assert!(h.go(&what).is_err(), "{what:?}");
            }
        }
        for to in [".ssh", ".ssh/new", "keys/new", "away/new", "/tmp/iliada-new", ".bashrc", "Documents/../../new"] {
            assert!(h.go(&["move", "Documents/Trips", to]).is_err(), "{to}");
            assert!(h.go(&["new-folder", to]).is_err(), "{to}");
            assert!(h.go(&["write", to, "x"]).is_err(), "{to}");
        }
        assert_eq!(std::fs::read_to_string(h.0.path().join(".ssh/id")).unwrap(), "secret");
        assert!(h.there("Documents/Trips"));
    }

    #[test]
    fn nothing_is_written_over_or_lost() {
        let h = home();
        h.go(&["write", "Documents/a.txt", "one"]).unwrap();
        h.go(&["append", "Documents/a.txt", "two"]).unwrap();
        assert!(h.go(&["read", "Documents/a.txt"]).unwrap().ends_with("one\ntwo\n"));
        h.go(&["copy", "Documents/a.txt", "Documents/Trips"]).unwrap();
        assert!(h.go(&["move", "Documents/a.txt", "Documents/Trips"]).is_err(), "taken");
        assert!(h.go(&["new-folder", "Documents/Trips"]).is_err(), "taken");
        assert!(h.there("Documents/a.txt"));
        assert!(h.go(&["write", "Documents/a.txt", "new"]).unwrap().contains("in the Trash"));
        assert_eq!(std::fs::read_to_string(h.0.path().join(".local/share/Trash/files/a.txt")).unwrap(), "one\ntwo\n");
        assert!(h.go(&["move", "Documents", "Documents/Trips"]).is_err(), "into itself");
        assert!(h.go(&["trash", "~"]).is_err() && h.go(&["move", "~", "Documents"]).is_err());
        h.go(&["move", "Documents/a.txt", "Documents/b.txt"]).unwrap();
        h.go(&["trash", "Documents/Trips"]).unwrap();
        assert!(h.there("Documents/b.txt") && !h.there("Documents/a.txt") && !h.there("Documents/Trips"));
    }
}
