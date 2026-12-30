//! Apps from their makers.
//!
//! Their licences don't let agora hand out copies, so each computer
//! downloads the maker's own package and makes the `.app` itself. The address
//! always leads to the newest version: the app list looks there every few
//! hours, and builds the app again when what is there has changed.

use iliada_bundle::PermissionRequest;
use iliada_types::Capability;

use crate::pipeline::IngestConfig;

/// What an app is for, as agora sorts and describes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Browser,
    /// Writes programs: may ask for the Projects folder and the programs of
    /// this computer (`Capability::Developer`).
    Developer,
}

#[derive(Debug)]
pub struct FromMaker {
    pub name: &'static str,
    /// What people type for it.
    pub names: &'static [&'static str],
    pub url: &'static str,
    /// The start of its app id; the package's name follows.
    vendor: &'static str,
    pub kind: Kind,
    /// Its icon before it is installed, in Iliada's icon theme.
    pub icon: &'static str,
    /// About how much it is to download, and how much room it takes, in MB.
    pub download: u32,
    pub room: u32,
    /// Made from VS Code's own code: started the same way.
    vscode: bool,
}

pub const FROM_MAKER: &[FromMaker] = &[
    FromMaker {
        name: "Google Chrome",
        names: &["chrome", "google-chrome", "google chrome", "google-chrome-stable"],
        url: "https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb",
        // As it always was: another id would be another app, without its data.
        vendor: "org.debian",
        kind: Kind::Browser,
        icon: "google-chrome",
        download: 152,
        room: 600,
        vscode: false,
    },
    FromMaker {
        name: "Visual Studio Code",
        names: &["vscode", "vs code", "visual studio code", "vs-code", "visual studio", "code editor"],
        url: "https://update.code.visualstudio.com/latest/linux-deb-x64/stable",
        vendor: "com.microsoft",
        kind: Kind::Developer,
        icon: "vscode",
        download: 263,
        room: 1600,
        vscode: true,
    },
    FromMaker {
        name: "Cursor",
        names: &["cursor", "cursor ai", "grok build"],
        url: "https://api2.cursor.sh/updates/download/golden/linux-x64-deb/cursor/latest",
        vendor: "co.anysphere",
        kind: Kind::Developer,
        icon: "cursor-editor",
        download: 193,
        room: 900,
        vscode: true,
    },
    FromMaker {
        name: "ChatGPT",
        names: &["chatgpt", "chat gpt", "codex", "openai codex", "openai"],
        url: "https://persistent.oaistatic.com/codex-app-prod/linux/deb/latest/chatgpt_amd64.deb",
        vendor: "com.openai",
        kind: Kind::Developer,
        icon: "chatgpt",
        download: 541,
        room: 1800,
        vscode: false,
    },
];

pub fn by_url(url: &str) -> Option<&'static FromMaker> {
    FROM_MAKER.iter().find(|m| m.url == url)
}

impl FromMaker {
    /// How it is built, where that differs from `usual`.
    pub fn settings(&self, usual: &IngestConfig) -> IngestConfig {
        let mut cfg = IngestConfig {
            vendor_prefix: self.vendor.into(),
            display_name: Some(self.name.into()),
            network: true,
            ..usual.clone()
        };
        if self.kind == Kind::Developer {
            cfg.permissions.push(PermissionRequest {
                capability: Capability::Developer,
                purpose: iliada_bundle::DEVELOPER_PURPOSE.into(),
            });
            cfg.args.push("--ozone-platform=wayland".into());
            // There is no keyring in a sandbox; the app's folder is its own.
            cfg.args.push("--password-store=basic".into());
            // One question when it first opens is enough. (Sound brings the
            // microphone with it for now, and Settings says so.)
            cfg.not_needed.push(Capability::Microphone);
            // ChatGPT says it is a browser and an office: a letter that is
            // opened must not go to it unless the person sends it there.
            cfg.not_offered_for = ["x-scheme-handler/http", "text/", "application/vnd."].map(String::from).into();
        }
        if self.vscode {
            // Iliada updates it.
            cfg.args.push("--disable-updates".into());
            // It starts itself in a shell to learn what the shell sets. There
            // it is without its libraries, and it told people of an error.
            // Its terminals set those things anyway.
            cfg.args.push("--force-disable-user-env".into());
            // A second start finds the first by a socket in this folder. The
            // usual one is new for each start; /tmp is shared by its copies.
            for (k, v) in [
                ("XDG_RUNTIME_DIR", "/tmp"),
                ("WAYLAND_DISPLAY", "/run/user/app/wayland-0"),
                ("PIPEWIRE_RUNTIME_DIR", "/run/user/app"),
            ] {
                cfg.env.insert(k.into(), v.into());
            }
        }
        cfg
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makers_apps_are_named_and_may_ask() {
        for m in FROM_MAKER {
            assert!(m.url.starts_with("https://"), "{}", m.name);
            assert_eq!(by_url(m.url).unwrap().name, m.name, "each has its own address");
            let cfg = m.settings(&IngestConfig::default());
            assert!(cfg.network);
            assert!(m.download > 0 && m.room > m.download, "{} says what it needs", m.name);
            assert_eq!(cfg.display_name.as_deref(), Some(m.name));
            let asks = cfg.permissions.iter().any(|p| p.capability == Capability::Developer);
            assert_eq!(asks, m.kind == Kind::Developer, "{}", m.name);
            assert_eq!(cfg.not_needed.contains(&Capability::Microphone), asks, "asks one thing: {}", m.name);
            let offered = |kind: &str| !cfg.not_offered_for.iter().any(|no| kind.starts_with(no));
            assert_eq!(offered("x-scheme-handler/https"), !asks, "{}", m.name);
            assert!(!asks || !offered("application/vnd.ms-excel"), "{}", m.name);
            let alone = cfg.args.iter().any(|a| a == "--force-disable-user-env");
            assert_eq!(alone, m.vscode, "it says the shell does not work: {}", m.name);
            assert!(offered("x-scheme-handler/codex") && offered("application/x-code-workspace"));
        }
        let chrome = FROM_MAKER[0].settings(&IngestConfig::default());
        assert_eq!(chrome.vendor_prefix, "org.debian", "it keeps its data");
        assert!(by_url("https://example.org/app.deb").is_none());
    }
}
