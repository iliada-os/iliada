//! This computer's programs, for apps that write code (`Capability::Developer`).
//!
//! They run inside the app's sandbox: git sees what the app sees. The app's
//! libraries are found through `LD_LIBRARY_PATH`, which programs from outside
//! must not get (they would load the app's, of other versions). So the app
//! finds each program under its name as a link to one small script, which
//! takes that away and starts the real one.

use std::collections::BTreeSet;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Where the app finds them.
pub const GUEST_TOOLS: &str = "/run/iliada/tools";
/// The script all the names lead to.
const START: &str = ".start";

/// The folders this computer's programs are in, the person's own first.
pub fn program_folders(home: &Path) -> Vec<PathBuf> {
    let user = std::env::var("USER").unwrap_or_default();
    [
        home.join(".nix-profile/bin"),
        Path::new("/etc/profiles/per-user").join(user).join("bin"),
        "/run/current-system/sw/bin".into(),
    ]
    .iter()
    // Where they really are: in the Nix store, which sandboxes have.
    .filter_map(|d| d.canonicalize().ok())
    .collect()
}

/// Makes the folder of names in `base` (Iliada's folder for the app), unless
/// it is there for the same programs already.
pub fn prepare(base: &Path, folders: &[PathBuf]) -> io::Result<PathBuf> {
    let dir = base.join("tools");
    let script = script(folders);
    if std::fs::read_to_string(dir.join(START)).is_ok_and(|old| old == script) {
        return Ok(dir);
    }
    std::fs::create_dir_all(base)?;
    // Beside it, then in its place: another start may be using the old one.
    let new = base.join(format!(".tools.{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&new);
    std::fs::create_dir(&new)?;
    let names: BTreeSet<_> = folders
        .iter()
        .flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten())
        .map(|e| e.file_name())
        .filter(|n| !n.to_string_lossy().starts_with('.'))
        .collect();
    for name in names {
        std::os::unix::fs::symlink(START, new.join(name))?;
    }
    std::fs::write(new.join(START), script)?;
    std::fs::set_permissions(new.join(START), std::fs::Permissions::from_mode(0o755))?;
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::rename(&new, &dir)?;
    Ok(dir)
}

fn script(folders: &[PathBuf]) -> String {
    let mut s = String::from("#!/bin/sh\nunset LD_LIBRARY_PATH GDK_PIXBUF_MODULE_FILE\nname=\"${0##*/}\"\n");
    for d in folders {
        let program = format!("\"{}/$name\"", d.display());
        s.push_str(&format!("[ -x {program} ] && exec {program} \"$@\"\n"));
    }
    s.push_str("echo \"$name is not on this computer any more\" >&2\nexit 127\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_start_without_the_apps_libraries() {
        let t = tempfile::tempdir().unwrap();
        let program = |folder: &str, name: &str, says: &str| {
            let dir = t.path().join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(name), format!("#!/bin/sh\necho {says} \"$1\" \"[$LD_LIBRARY_PATH]\"\n")).unwrap();
            std::fs::set_permissions(dir.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
            dir
        };
        let mine = program("mine", "git", "mine");
        let system = program("system", "git", "system");
        program("system", "make", "make");
        let folders = [mine.clone(), system];
        let run = |dir: &Path, name: &str| {
            let out = std::process::Command::new(dir.join(name))
                .arg("two words")
                .env("LD_LIBRARY_PATH", "/app/lib")
                .output()
                .unwrap();
            String::from_utf8(out.stdout).unwrap()
        };
        let dir = prepare(&t.path().join("host"), &folders).unwrap();
        assert_eq!(run(&dir, "git"), "mine two words []\n", "the person's own comes first");
        assert_eq!(run(&dir, "make"), "make two words []\n");
        // Made again only when the programs' folders are others.
        std::fs::write(dir.join("mark"), "").unwrap();
        prepare(&t.path().join("host"), &folders).unwrap();
        assert!(dir.join("mark").exists());
        prepare(&t.path().join("host"), &folders[1..]).unwrap();
        assert!(!dir.join("mark").exists());
        assert_eq!(run(&dir, "git"), "system two words []\n");
    }
}
