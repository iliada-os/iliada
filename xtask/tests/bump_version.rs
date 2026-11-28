//! scripts/bump-version.sh on a temporary copy of the repository: every
//! version location changes, third-party crates in the lock files do not,
//! and the changelog's Unreleased notes move under the new version.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const WORKSPACES: [&str; 2] = ["Cargo.toml", "apps/Cargo.toml"];
const LOCKS: [&str; 3] = ["Cargo.lock", "apps/Cargo.lock", "nix/patches/cosmic-settings-iliada.Cargo.lock"];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_owned()
}

/// The tracked files of the repository, copied to a fresh temporary folder.
fn copy_repo(name: &str) -> PathBuf {
    let dest = std::env::temp_dir().join(format!("iliada-bump-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dest);
    let out = Command::new("git").args(["ls-files", "-z"]).current_dir(repo()).output().expect("git ls-files");
    assert!(out.status.success(), "git ls-files failed");
    for file in out.stdout.split(|b| *b == 0).filter(|f| !f.is_empty()) {
        let rel = Path::new(std::str::from_utf8(file).unwrap());
        let (from, to) = (repo().join(rel), dest.join(rel));
        if !from.is_file() {
            continue; // deleted in the working tree
        }
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(&from, &to).unwrap();
    }
    dest
}

fn read(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

fn bump(dir: &Path, args: &[&str]) -> Output {
    Command::new("bash")
        .arg("scripts/bump-version.sh")
        .args(args)
        .env("ILIADA_RELEASE_DATE", "2030-01-02")
        .current_dir(dir)
        .output()
        .expect("run bump-version.sh")
}

/// The next patch version after `v`.
fn next_patch(v: &str) -> String {
    let parts: Vec<u64> = v.split('.').map(|p| p.parse().unwrap()).collect();
    format!("{}.{}.{}", parts[0], parts[1], parts[2] + 1)
}

/// (name, version, source) of each package in a Cargo.lock.
fn packages(lock: &str) -> Vec<(String, String, Option<String>)> {
    lock.split("[[package]]")
        .skip(1)
        .map(|block| {
            let field = |key: &str| {
                block
                    .lines()
                    .find_map(|l| l.strip_prefix(&format!("{key} = \"")))
                    .map(|v| v.trim_end_matches('"').to_owned())
            };
            (field("name").unwrap(), field("version").unwrap(), field("source"))
        })
        .collect()
}

fn workspace_version(manifest: &str) -> String {
    let package = manifest.split("[workspace.package]").nth(1).expect("[workspace.package]");
    package.lines().find_map(|l| l.strip_prefix("version = \"")).expect("version").trim_end_matches('"').to_owned()
}

const CHANGELOG: &str =
    "# Changelog\n\n## Unreleased\n\n- **Something new**: it works.\n\n## 0.0.1 (2020-01-01)\n\n- The first one.\n";

#[test]
fn bumps_every_version_location_and_dates_the_changelog() {
    let dir = copy_repo("ok");
    std::fs::write(dir.join("CHANGELOG.md"), CHANGELOG).unwrap();
    let old = read(&dir, "VERSION").trim().to_owned();
    let new = next_patch(&old);
    let before: Vec<String> = LOCKS.iter().map(|l| read(&dir, l)).collect();

    let out = bump(&dir, &[&new, "--skip-cargo-check"]);
    assert!(out.status.success(), "bump failed: {}", String::from_utf8_lossy(&out.stderr));

    assert_eq!(read(&dir, "VERSION").trim(), new);
    for w in WORKSPACES {
        assert_eq!(workspace_version(&read(&dir, w)), new, "{w}");
    }
    for (lock, before) in LOCKS.iter().zip(&before) {
        let (old_pkgs, new_pkgs) = (packages(before), packages(&read(&dir, lock)));
        assert_eq!(old_pkgs.len(), new_pkgs.len(), "{lock}: packages added or removed");
        let mut ours = 0;
        for ((name, v0, source), (name1, v1, source1)) in old_pkgs.iter().zip(&new_pkgs) {
            assert_eq!((name, source), (name1, source1), "{lock}: order changed");
            if name.starts_with("iliada-") && source.is_none() {
                assert_eq!(v1, &new, "{lock}: {name} not bumped");
                ours += 1;
            } else {
                assert_eq!(v0, v1, "{lock}: third-party {name} changed");
            }
        }
        assert!(ours > 0, "{lock}: no iliada crates");
        // Only version lines differ.
        let strip = |s: &str| s.lines().filter(|l| !l.starts_with("version = ")).collect::<Vec<_>>().join("\n");
        assert_eq!(strip(before), strip(&read(&dir, lock)), "{lock}: more than versions changed");
    }
    let changelog = read(&dir, "CHANGELOG.md");
    let expected = format!(
        "# Changelog\n\n## Unreleased\n\n## {new} (2030-01-02)\n\n- **Something new**: it works.\n\n## 0.0.1 (2020-01-01)\n\n- The first one.\n"
    );
    assert_eq!(changelog, expected);

    // The release notes the workflows take from the changelog.
    let notes = Command::new("bash").args(["scripts/changelog-section.sh", &new]).current_dir(&dir).output().unwrap();
    assert!(notes.status.success());
    assert_eq!(String::from_utf8_lossy(&notes.stdout), "- **Something new**: it works.\n");

    // The bumped lock files still fit their workspace (when the Cargo cache
    // has everything; it may not, offline).
    let check = |d: &Path| {
        Command::new("cargo")
            .args(["metadata", "--offline", "--locked", "--format-version", "1", "--manifest-path"])
            .arg(d.join("Cargo.toml"))
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    };
    if check(&repo()) {
        assert!(check(&dir), "Cargo.lock no longer matches the workspace");
    } else {
        eprintln!("skipped cargo metadata --offline: the Cargo cache is not complete");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn refuses_bad_versions_and_empty_notes() {
    let dir = copy_repo("refuse");
    std::fs::write(dir.join("CHANGELOG.md"), CHANGELOG).unwrap();
    let old = read(&dir, "VERSION").trim().to_owned();
    let snapshot = || -> BTreeSet<String> {
        ["VERSION", "CHANGELOG.md"].iter().chain(WORKSPACES.iter()).chain(LOCKS.iter()).map(|f| read(&dir, f)).collect()
    };
    let untouched = snapshot();
    for (args, why) in [
        (vec!["1.2"], "not a version"),
        (vec!["v1.2.3"], "not a version"),
        (vec![old.as_str()], "not higher"),
        (vec!["0.0.1"], "not higher"),
    ] {
        let out = bump(&dir, &args);
        assert!(!out.status.success(), "{args:?} was accepted");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(why), "{args:?}: {err}");
        assert_eq!(snapshot(), untouched, "{args:?} changed files");
    }
    std::fs::write(dir.join("CHANGELOG.md"), "# Changelog\n\n## Unreleased\n\n## 0.0.1 (2020-01-01)\n\n- x\n").unwrap();
    let out = bump(&dir, &[&next_patch(&old), "--skip-cargo-check"]);
    assert!(!out.status.success(), "an empty Unreleased section was accepted");
    assert!(String::from_utf8_lossy(&out.stderr).contains("empty"));
    assert_eq!(read(&dir, "VERSION").trim(), old, "VERSION changed although the bump was refused");
    std::fs::remove_dir_all(&dir).unwrap();
}
