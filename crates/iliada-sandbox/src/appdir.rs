//! Writing into an app's own folder from outside its sandbox.
//!
//! The app decides what is in that folder, also links: following one that
//! it left there could write over, or read, any of the person's files. So
//! nothing here follows a link. Folders are opened one level at a time, a
//! link in the way is removed, and a file takes its place in one step.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::OwnedFd;
use std::path::{Component, Path, PathBuf};

use rustix::fs::{AtFlags, CWD, Mode, OFlags, linkat, mkdirat, openat, renameat, unlinkat};
use rustix::io::Errno;

/// Where Iliada keeps the files it shows an app read-only: next to the
/// app's folder, not in it, so the app can't put anything in their place.
pub fn host_files(data_dir: &Path) -> PathBuf {
    let name = data_dir.file_name().unwrap_or(OsStr::new("app"));
    data_dir.with_file_name(".host").join(name)
}

const FOLDER: OFlags = OFlags::DIRECTORY.union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);

/// A folder of the app's, open.
#[derive(Debug)]
pub struct Folder(OwnedFd);

impl Folder {
    /// `data_dir/rel`, making the folders that are missing. `data_dir`
    /// itself is Iliada's: its path is trusted, what is in it is not.
    pub fn make(data_dir: &Path, rel: &str) -> io::Result<Self> {
        let mut at = openat(CWD, data_dir, OFlags::DIRECTORY | OFlags::CLOEXEC, Mode::empty())?;
        for part in Path::new(rel).components() {
            let Component::Normal(name) = part else {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a path inside the app's folder"));
            };
            at = match openat(&at, name, FOLDER, Mode::empty()) {
                Ok(next) => next,
                Err(e) => {
                    // A link, or a file: not what belongs here.
                    if e != Errno::NOENT {
                        unlinkat(&at, name, AtFlags::empty())?;
                    }
                    match mkdirat(&at, name, Mode::from_raw_mode(0o755)) {
                        Ok(()) | Err(Errno::EXIST) => {}
                        Err(e) => return Err(e.into()),
                    }
                    openat(&at, name, FOLDER, Mode::empty())?
                }
            };
        }
        Ok(Self(at))
    }

    /// Writes `name` anew; what was there (a link too) is replaced.
    pub fn write(&self, name: &str, contents: &[u8]) -> io::Result<()> {
        // Its own for each start: two at once shared one, and one of them
        // failed ("File exists").
        let new = format!(".{name}.{}.new", unique());
        self.create(&new)?.write_all(contents)?;
        Ok(renameat(&self.0, &new, &self.0, name)?)
    }

    /// A new, empty file called `name`.
    pub fn create(&self, name: impl AsRef<OsStr>) -> io::Result<File> {
        let name = name.as_ref();
        self.remove(name)?;
        let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        Ok(openat(&self.0, name, flags, Mode::from_raw_mode(0o644))?.into())
    }

    /// Opens `name` for reading, if it is an ordinary file.
    pub fn open(&self, name: impl AsRef<OsStr>) -> io::Result<File> {
        // Not waiting: a pipe under this name would never open.
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let file = File::from(openat(&self.0, name.as_ref(), flags, Mode::empty())?);
        if !file.metadata()?.is_file() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "not an ordinary file"));
        }
        Ok(file)
    }

    /// Makes `name` another name (a hard link) of `original`.
    pub fn link(&self, original: &Path, name: impl AsRef<OsStr>) -> io::Result<()> {
        self.remove(name.as_ref())?;
        Ok(linkat(CWD, original, &self.0, name.as_ref(), AtFlags::empty())?)
    }

    /// Removes the file or link `name`; nothing there is fine.
    pub fn remove(&self, name: impl AsRef<OsStr>) -> io::Result<()> {
        match unlinkat(&self.0, name.as_ref(), AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    /// Removes the files and links in this folder.
    pub fn clear(&self) -> io::Result<()> {
        for entry in rustix::fs::Dir::read_from(&self.0)? {
            let entry = entry?;
            if !matches!(entry.file_name().to_bytes(), b"." | b"..") {
                let _ = unlinkat(&self.0, entry.file_name(), AtFlags::empty());
            }
        }
        Ok(())
    }
}

/// Another one each time, in this program and among those running now.
fn unique() -> String {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

/// Tells an app where the folders it may use are (`g_get_user_special_dir`,
/// Qt's standard paths): HandBrake saves to Videos, not to its own hidden
/// folder. `names` as in a home: `Videos`, `Downloads`.
pub fn write_user_dirs<'a>(data_dir: &Path, names: impl Iterator<Item = &'a str>) -> io::Result<()> {
    let mut text = String::from("# Written by Iliada each time the app starts: the folders it may use.\n");
    for name in names {
        let key = if name == "Downloads" { "DOWNLOAD".to_owned() } else { name.to_uppercase() };
        text.push_str(&format!("XDG_{key}_DIR=\"$HOME/{name}\"\n"));
    }
    Folder::make(data_dir, ".config")?.write("user-dirs.dirs", text.as_bytes())
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::os::unix::fs::symlink;

    use super::*;

    /// An app's folder, and a file of the person's that it wants.
    fn places() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let (data, home) = (t.path().join("apps/org.example.app"), t.path().join("home"));
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("secret"), "mine").unwrap();
        (t, data, home)
    }

    /// Two starts of an app at once: one said "File exists" and did not open.
    #[test]
    fn starts_at_the_same_time_do_not_get_in_each_others_way() {
        let (_t, data, _) = places();
        std::thread::scope(|s| {
            let starts: Vec<_> = (0..8)
                .map(|_| {
                    s.spawn(|| {
                        for _ in 0..200 {
                            write_user_dirs(&data, ["Pictures"].into_iter())?;
                        }
                        io::Result::Ok(())
                    })
                })
                .collect();
            for start in starts {
                start.join().unwrap().unwrap();
            }
        });
        let left: Vec<_> = std::fs::read_dir(data.join(".config")).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, ["user-dirs.dirs"]);
    }

    #[test]
    fn a_link_left_by_the_app_is_replaced_not_followed() {
        let (_t, data, home) = places();
        // In place of a folder on the way.
        symlink(&home, data.join(".cache")).unwrap();
        Folder::make(&data, ".cache/iliada").unwrap().write("secret", b"new").unwrap();
        assert_eq!(std::fs::read_dir(&home).unwrap().count(), 1, "nothing was made in the person's folder");
        assert_eq!(std::fs::read(data.join(".cache/iliada/secret")).unwrap(), b"new");
        // In place of the file, and of the one written first.
        for name in ["passwd", ".passwd.new"] {
            symlink(home.join("secret"), data.join(".cache/iliada").join(name)).unwrap();
        }
        Folder::make(&data, ".cache/iliada").unwrap().write("passwd", b"new").unwrap();
        assert_eq!(std::fs::read(home.join("secret")).unwrap(), b"mine");
        assert_eq!(std::fs::read(data.join(".cache/iliada/passwd")).unwrap(), b"new");
    }

    #[test]
    fn reading_does_not_follow_a_link_or_wait_for_a_pipe() {
        let (_t, data, home) = places();
        let folder = Folder::make(&data, "opened").unwrap();
        symlink(home.join("secret"), data.join("opened/a")).unwrap();
        assert!(folder.open("a").is_err());
        rustix::fs::mkdirat(&folder.0, "b", Mode::from_raw_mode(0o755)).unwrap();
        assert!(folder.open("b").is_err());
        folder.write("c", b"text").unwrap();
        let mut text = String::new();
        folder.open("c").unwrap().read_to_string(&mut text).unwrap();
        assert_eq!(text, "text");
        folder.clear().unwrap();
        assert!(!data.join("opened/a").exists() && !data.join("opened/c").exists());
        assert!(home.join("secret").exists());
    }

    #[test]
    fn only_paths_inside_the_folder() {
        let (_t, data, _) = places();
        assert!(Folder::make(&data, "../other").is_err());
        assert!(Folder::make(&data, "/etc").is_err());
    }

    #[test]
    fn the_folders_an_app_may_use() {
        let (_t, data, _) = places();
        write_user_dirs(&data, ["Videos", "Downloads"].into_iter()).unwrap();
        let text = std::fs::read_to_string(data.join(".config/user-dirs.dirs")).unwrap();
        assert!(text.contains("XDG_VIDEOS_DIR=\"$HOME/Videos\"\n"));
        assert!(text.contains("XDG_DOWNLOAD_DIR=\"$HOME/Downloads\"\n"));
        assert!(!text.contains("MUSIC"));
    }

    #[test]
    fn what_an_app_is_shown_is_kept_out_of_its_reach() {
        let data = Path::new("/home/alex/.local/share/iliada/apps/org.example.app");
        let host = host_files(data);
        assert!(!host.starts_with(data));
        assert_eq!(host, Path::new("/home/alex/.local/share/iliada/apps/.host/org.example.app"));
    }
}
