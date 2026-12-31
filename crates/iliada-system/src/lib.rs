//! The Iliada system service.
//!
//! Everything that changes the system (command-line tools, services,
//! updates, backups) goes through one root service, `iliada-systemd`, so the
//! `iliada` command and the Settings app never need `sudo`: the service
//! checks that whoever is asking is an administrator (a member of `wheel`)
//! from the socket's credentials, and does the work itself.
//!
//! The system's configuration is `/etc/iliada`, a git repository: every
//! change is a commit, and backups are that history, pushed to GitHub.

pub mod apply;
pub mod auth;
pub mod backup;
pub mod client;
pub mod feedback;
pub mod github;
pub mod init;
pub mod limits;
pub mod one_window;
pub mod protocol;
pub mod settings;
pub mod software;
pub mod update;
pub mod users;

use std::path::PathBuf;

pub const SOCKET: &str = "/run/iliada-system/socket";

/// `/etc/iliada` (`ILIADA_CONFIG_DIR` overrides it).
pub fn config_dir() -> PathBuf {
    std::env::var_os("ILIADA_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| "/etc/iliada".into())
}

/// One recorded change to this computer's configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// Seconds since the Unix epoch.
    pub time: u64,
    /// What changed ("Enable ssh", "Add tools: python3").
    pub what: String,
}

impl Change {
    /// What changed, in the language of the session. It is recorded in
    /// English, whatever the language was then.
    pub fn shown(&self) -> String {
        if iliada_types::lang::in_greek() { in_greek(&self.what) } else { self.what.clone() }
    }
}

fn in_greek(what: &str) -> String {
    const WHOLE: &[(&str, &str)] = &[
        ("Assistant settings", "Ρυθμίσεις του Ομήρου"),
        ("Apply configuration", "Εφαρμογή ρυθμίσεων"),
        ("Take test updates", "Λήψη δοκιμαστικών ενημερώσεων"),
        ("Take only releases", "Λήψη μόνο κανονικών εκδόσεων"),
        (
            "Keep this computer's settings (the restored ones did not apply)",
            "Διατήρηση των ρυθμίσεων αυτού του υπολογιστή (όσες επαναφέρθηκαν δεν εφαρμόστηκαν)",
        ),
        ("Restored from the Iliada account", "Επαναφορά από τον λογαριασμό Ιλιάδας"),
        ("Repaired after an unexpected shutdown", "Επιδιόρθωση μετά από απρόσμενο τερματισμό"),
        ("Lock Iliada", "Καταγραφή της έκδοσης της Ιλιάδας"),
        ("Installed", "Εγκατάσταση"),
    ];
    // The longer ones first: "Install" is also the start of "Installed".
    const STARTS: &[(&str, &str)] = &[
        ("Add tools: ", "Προσθήκη εργαλείων: "),
        ("Remove tools: ", "Αφαίρεση εργαλείων: "),
        ("Don't start at boot: ", "Χωρίς εκκίνηση με τον υπολογιστή: "),
        ("Start at boot: ", "Εκκίνηση με τον υπολογιστή: "),
        ("Language: ", "Γλώσσα: "),
        ("Update Iliada to ", "Ενημέρωση της Ιλιάδας σε "),
        ("Initial configuration for ", "Αρχικές ρυθμίσεις για: "),
        ("Changes on ", "Αλλαγές στον υπολογιστή "),
        ("Restored onto ", "Επαναφορά στον υπολογιστή "),
        ("Install ", "Εγκατάσταση: "),
        ("Remove ", "Αφαίρεση: "),
    ];
    if let Some((_, el)) = WHOLE.iter().find(|(en, _)| *en == what) {
        return (*el).to_owned();
    }
    // As `limits::set` says it.
    if let Some(((k, v), who)) = what
        .strip_prefix("Limit ")
        .and_then(|r| r.split_once(" for "))
        .and_then(|(l, who)| Some((l.split_once(" to ")?, who)))
    {
        return format!("Όριο για {who}: {k} = {v}");
    }
    if let Some((k, who)) = what.strip_prefix("Remove the limit on ").and_then(|r| r.split_once(" for ")) {
        return format!("Αφαίρεση ορίου για {who}: {k}");
    }
    STARTS
        .iter()
        .find_map(|(en, el)| what.strip_prefix(en).map(|rest| format!("{el}{rest}")))
        .unwrap_or_else(|| what.to_owned())
}

/// The newest `count` changes to /etc/iliada (every change made through
/// Settings, agora, the `iliada` command or the assistant is recorded).
pub fn changes(count: usize) -> anyhow::Result<Vec<Change>> {
    use anyhow::Context;
    let dir = config_dir();
    let out = std::process::Command::new("git")
        .arg("-c")
        .arg(format!("safe.directory={}", dir.display()))
        .arg("-C")
        .arg(&dir)
        .args(["log", "-n", &count.to_string(), "--format=%at %s"])
        .output()
        .context("git is needed to read the history")?;
    anyhow::ensure!(
        out.status.success(),
        iliada_types::lang::either(
            "Nothing has changed on this computer yet.",
            "Δεν έχει αλλάξει ακόμη κάτι σε αυτόν τον υπολογιστή."
        )
    );
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.split_once(' '))
        .map(|(t, what)| Change { time: t.parse().unwrap_or(0), what: what.to_owned() })
        .collect())
}

/// How long ago `t` (seconds since 1970) was, in words: "just now",
/// "1 hour ago", "3 days ago". One wording for Settings, Homer and the
/// `iliada` command.
pub fn ago(t: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(t);
    ago_from(now.saturating_sub(t))
}

fn ago_from(secs: u64) -> String {
    let greek = iliada_types::lang::in_greek();
    let count = |n: u64, unit: &str, one: &str, more: &str| match (greek, n) {
        (true, 1) => format!("πριν από 1 {one}"),
        (true, _) => format!("πριν από {n} {more}"),
        (false, 1) => format!("1 {unit} ago"),
        (false, _) => format!("{n} {unit}s ago"),
    };
    match secs {
        s if s < 90 => iliada_types::lang::either("just now", "μόλις τώρα").into(),
        s if s < 90 * 60 => count(s / 60, "minute", "λεπτό", "λεπτά"),
        s if s < 36 * 3600 => count(s / 3600, "hour", "ώρα", "ώρες"),
        s => count(s / 86400, "day", "ημέρα", "ημέρες"),
    }
}

#[cfg(test)]
mod ago_tests {
    use super::{ago_from, in_greek};
    use iliada_types::lang;

    #[test]
    fn reads_like_a_person_would_say_it() {
        assert_eq!(ago_from(10), "just now");
        assert_eq!(ago_from(5 * 60), "5 minutes ago");
        assert_eq!(ago_from(90 * 60), "1 hour ago");
        assert_eq!(ago_from(3 * 3600), "3 hours ago");
        assert_eq!(ago_from(36 * 3600), "1 day ago");
        assert_eq!(ago_from(3 * 86400), "3 days ago");
        lang::with(true, || {
            assert_eq!(ago_from(10), "μόλις τώρα");
            assert_eq!(ago_from(5 * 60), "πριν από 5 λεπτά");
            assert_eq!(ago_from(90 * 60), "πριν από 1 ώρα");
            assert_eq!(ago_from(3 * 86400), "πριν από 3 ημέρες");
        });
    }

    #[test]
    fn every_recorded_change_reads_in_greek() {
        // Every message the service records, taken from the code itself.
        let code = [
            include_str!("bin/iliada-systemd.rs"),
            include_str!("init.rs").split("#[cfg(test)]").next().unwrap(),
            include_str!("backup.rs").split("#[cfg(test)]").next().unwrap(),
        ];
        let mut seen = 0;
        for file in code {
            for call in ["commit_all(", "change_settings(&doc, "] {
                for line in file.split(call).skip(1) {
                    let Some(said) = line.lines().next().and_then(|l| l.split('"').nth(1)) else { continue };
                    if said.starts_with('{') {
                        continue; // The words are chosen just before, below.
                    }
                    seen += 1;
                    let what = said.replace("{}", "x").replace("{locale}", "x").replace("{hostname}", "x");
                    assert_ne!(in_greek(&what), what, "{what} has no Greek");
                }
            }
        }
        assert!(seen > 10, "only {seen} found");
        assert_eq!(in_greek("Install printing"), "Εγκατάσταση: printing");
        assert_eq!(in_greek("Don't start at boot: ssh"), "Χωρίς εκκίνηση με τον υπολογιστή: ssh");
        assert_eq!(in_greek("Limit camera to ask for all apps"), "Όριο για all apps: camera = ask");
        assert_eq!(in_greek("Remove the limit on camera for all apps"), "Αφαίρεση ορίου για all apps: camera");
        // A person's own commit stays as they wrote it.
        assert_eq!(in_greek("my change"), "my change");
    }
}
