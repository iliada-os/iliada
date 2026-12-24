//! What a long job is doing, in words for people.
//!
//! The system service passes on every line that git and nix write
//! ("remote: Compressing objects: 1% (1/54)", "path:/etc/iliada/source?...").
//! Those belong in the log. Settings shows which step they belong to.

/// In the order they come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Preparing,
    Downloading,
    Installing,
    Finishing,
}

/// The step a line belongs to; None when it does not say (the step stays).
pub fn step(line: &str) -> Option<Step> {
    let line = line.trim_start();
    let starts = |words: &[&str]| words.iter().any(|w| line.starts_with(w));
    if starts(&[
        "activating ",
        "setting up ",
        "reloading ",
        "restarting ",
        "starting ",
        "stopping ",
        "the following ",
        "updating GRUB",
        "updating the boot",
        "Done. ",
    ]) {
        Some(Step::Finishing)
    } else if starts(&["building '/nix/store", "Installing your apps"]) {
        Some(Step::Installing)
    } else if starts(&["copying path", "copying ", "downloading ", "Downloading "]) || line.contains("will be fetched")
    {
        Some(Step::Downloading)
    } else if starts(&[
        "Looking up ",
        "Checking ",
        "building the system configuration",
        "evaluating ",
        "fetching ",
        "updating lock file",
        "remote: ",
        "Receiving objects",
    ]) {
        Some(Step::Preparing)
    } else {
        None
    }
}

impl Step {
    pub fn words(self) -> String {
        match self {
            Step::Preparing => crate::fl!("step-preparing"),
            Step::Downloading => crate::fl!("step-downloading"),
            Step::Installing => crate::fl!("step-installing"),
            Step::Finishing => crate::fl!("step-finishing"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_from_an_update_become_steps() {
        for (line, want) in [
            ("remote: Compressing objects:   1% (1/54)\rremote: Compressing ob", Some(Step::Preparing)),
            ("Receiving objects: 100% (591673/591673), 220.47 MiB |", Some(Step::Preparing)),
            ("building the system configuration...", Some(Step::Preparing)),
            ("Downloading Iliada 0.2.19", Some(Step::Downloading)),
            ("these 212 paths will be fetched (840.1 MiB download, 2.1 GiB unpacked):", Some(Step::Downloading)),
            ("copying path '/nix/store/abc-git' from 'https://cache.nixos.org'...", Some(Step::Downloading)),
            ("building '/nix/store/abc-etc.drv'...", Some(Step::Installing)),
            ("activating the configuration...", Some(Step::Finishing)),
            ("restarting the following units: dbus.service", Some(Step::Finishing)),
            // These say nothing to anyone: the step before them stays.
            (" * [new branch]        master     -> master", None),
            ("  → 'path:/etc/iliada/source?lastModified=1&narHash=sha256-x'", None),
            ("", None),
        ] {
            assert_eq!(step(line), want, "{line:?}");
        }
    }

    #[test]
    fn a_job_only_moves_forward() {
        let mut now = None;
        for line in ["fetching x", "building '/nix/store/a.drv'...", "copying path '/nix/store/b'", " -> master"] {
            now = now.max(step(line));
        }
        assert_eq!(now, Some(Step::Installing));
    }
}
