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

/// Why a job did not work, when a program's own output says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    NoSpace,
    NoInternet,
    Unknown,
}

/// None when the error is already written for people.
pub fn why(error: &str) -> Option<Why> {
    // As `iliada_system::apply` hands over what a program wrote.
    let (_, output) = error.split_once(" failed:\n")?;
    let says = |words: &[&str]| words.iter().any(|w| output.contains(w));
    Some(if says(&["No space left on device"]) {
        Why::NoSpace
    } else if says(&[
        "Could not resolve host",
        "Couldn't resolve host",
        "Temporary failure in name resolution",
        "Could not connect to server",
        "Couldn't connect to server",
        "Failed to connect to",
        "Network is unreachable",
        "unable to download",
    ]) {
        Why::NoInternet
    } else {
        Why::Unknown
    })
}

/// The error as Settings shows it. All of it is in the system's log.
pub fn in_plain_words(error: String) -> String {
    match why(&error) {
        None => error,
        Some(Why::NoSpace) => crate::fl!("job-no-space"),
        Some(Why::NoInternet) => crate::fl!("job-no-internet"),
        Some(Why::Unknown) => crate::fl!("job-failed"),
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

    #[test]
    fn a_failed_job_is_told_in_plain_words() {
        let nix = |text: &str| format!("nothing was changed: nixos-rebuild failed:\nerror: {text}");
        assert_eq!(why(&nix("writing to file: No space left on device")), Some(Why::NoSpace));
        assert_eq!(why(&nix("unable to download 'https://example.org': timed out")), Some(Why::NoInternet));
        assert_eq!(why(&nix("Failed to fetch git repository 'file:///etc/iliada'")), Some(Why::Unknown));
        let shown = in_plain_words(nix("Failed to fetch git repository 'file:///etc/iliada'"));
        assert!(!shown.contains("nix") && !shown.contains('\n'), "{shown}");
        // Already for people: as it is.
        let plain = "Not allowed: this needs the administrator password.";
        assert_eq!(in_plain_words(plain.into()), plain);
    }
}
