//! COSMIC Settings builds Iliada's pages in, from a list of libraries of its
//! own. A library added to one of Iliada's crates is missing there until the
//! list is updated, and only building COSMIC Settings showed it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Each of Iliada's own crates in a `Cargo.lock`, with what it uses (without
/// the version, which is only there when a library is in the list twice).
fn ours(lock: &str) -> BTreeMap<String, BTreeSet<String>> {
    let quoted = |line: &str| line.split('"').nth(1).unwrap_or_default().to_owned();
    lock.split("[[package]]")
        .filter_map(|block| {
            let name = quoted(block.lines().find(|l| l.starts_with("name = "))?);
            let uses = block
                .lines()
                .filter(|l| l.starts_with(" \""))
                .map(|l| quoted(l).split(' ').next().unwrap_or_default().to_owned())
                .collect();
            name.starts_with("iliada").then_some((name, uses))
        })
        .collect()
}

#[test]
fn cosmic_settings_knows_every_library_iliada_uses() {
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    // Not there when Nix builds only the core.
    let Ok(settings) = std::fs::read_to_string(top.join("nix/patches/cosmic-settings-iliada.Cargo.lock")) else {
        return;
    };
    let apps = ours(&std::fs::read_to_string(top.join("apps/Cargo.lock")).unwrap());
    let settings = ours(&settings);
    assert!(settings.contains_key("iliada-settings"));
    for (name, uses) in settings {
        assert_eq!(uses, apps[&name], "{name}: update nix/patches/cosmic-settings-iliada.Cargo.lock");
    }
}

#[test]
fn a_missing_library_is_noticed() {
    let lock = "version = 4\n\n[[package]]\nname = \"iliada-x\"\nversion = \"1\"\ndependencies = [\n \"phf 0.12.1\",\n \"url\",\n]\n\n[[package]]\nname = \"url\"\nversion = \"2\"\n";
    assert_eq!(ours(lock), [("iliada-x".to_owned(), ["phf".to_owned(), "url".to_owned()].into())].into());
}
