//! Apps from their makers.
//!
//! Their licences don't let agora hand out copies, so each computer
//! downloads the maker's own package and makes the `.app` itself. The address
//! always leads to the newest version: the app list looks there every few
//! hours, and builds the app again when what is there has changed. Some makers
//! have no such address: what is followed is their list of packages, which names the
//! newest one and its checksum.

use anyhow::{Context, Result};
use iliada_bundle::{INFERRED_PURPOSE, PermissionRequest};
use iliada_types::Capability;

use crate::index::PackageIndex;
use crate::pipeline::{IngestConfig, Source};

/// What an app is for, as agora sorts and describes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Browser,
    /// Writes programs: may ask for the Projects folder and the programs of
    /// this computer (`Capability::Developer`).
    Developer,
    Music,
    Chat,
    Mail,
    Passwords,
}

/// What an app is built on, which decides how it is started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Made {
    /// A browser made from Chromium.
    Chromium,
    /// A web page with a browser of its own.
    Electron,
    /// The same, and the package only fetches the app when it first opens.
    Fetched,
    /// Made from VS Code's own code.
    VsCode,
    /// The same, but it stops at a question about encryption where there is
    /// no keyring, unless it is told that this is fine.
    Element,
    /// Telegram's one program.
    Telegram,
    /// Another program made with Qt.
    Qt,
}

#[derive(Debug)]
pub struct FromMaker {
    pub name: &'static str,
    /// What people type for it.
    pub names: &'static [&'static str],
    pub url: &'static str,
    /// `url` is a list of packages (Debian's `Packages`): the one to take.
    pub listed_as: Option<&'static str>,
    /// The start of its app id; the package's name follows.
    vendor: &'static str,
    pub kind: Kind,
    /// Its icon before it is installed, in Iliada's icon theme.
    pub icon: &'static str,
    /// About how much it is to download, and how much room it takes, in MB.
    pub download: u32,
    pub room: u32,
    made: Made,
}

pub const FROM_MAKER: &[FromMaker] = &[
    FromMaker {
        name: "Google Chrome",
        names: &["chrome", "google-chrome", "google chrome", "google-chrome-stable"],
        url: "https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb",
        listed_as: None,
        // As it always was: another id would be another app, without its data.
        vendor: "org.debian",
        kind: Kind::Browser,
        icon: "google-chrome",
        download: 152,
        room: 600,
        made: Made::Chromium,
    },
    FromMaker {
        name: "Visual Studio Code",
        names: &["vscode", "vs code", "visual studio code", "vs-code", "visual studio", "code editor"],
        url: "https://update.code.visualstudio.com/latest/linux-deb-x64/stable",
        listed_as: None,
        vendor: "com.microsoft",
        kind: Kind::Developer,
        icon: "vscode",
        download: 263,
        room: 1600,
        made: Made::VsCode,
    },
    FromMaker {
        name: "Cursor",
        names: &["cursor", "cursor ai", "grok build"],
        url: "https://api2.cursor.sh/updates/download/golden/linux-x64-deb/cursor/latest",
        listed_as: None,
        vendor: "co.anysphere",
        kind: Kind::Developer,
        icon: "cursor-editor",
        download: 193,
        room: 900,
        made: Made::VsCode,
    },
    FromMaker {
        name: "ChatGPT",
        names: &["chatgpt", "chat gpt", "codex", "openai codex", "openai"],
        url: "https://persistent.oaistatic.com/codex-app-prod/linux/deb/latest/chatgpt_amd64.deb",
        listed_as: None,
        vendor: "com.openai",
        kind: Kind::Developer,
        icon: "chatgpt",
        download: 541,
        room: 1800,
        made: Made::Electron,
    },
    FromMaker {
        name: "Spotify",
        names: &["spotify", "spotify-client"],
        url: "https://repository.spotify.com/dists/stable/non-free/binary-amd64/Packages",
        listed_as: Some("spotify-client"),
        vendor: "com.spotify",
        kind: Kind::Music,
        icon: "spotify",
        download: 190,
        room: 540,
        made: Made::Electron,
    },
    FromMaker {
        name: "Signal",
        names: &["signal", "signal-desktop"],
        url: "https://updates.signal.org/desktop/apt/dists/xenial/main/binary-amd64/Packages",
        listed_as: Some("signal-desktop"),
        vendor: "org.signal",
        kind: Kind::Chat,
        icon: "signal-desktop",
        download: 135,
        room: 510,
        made: Made::Electron,
    },
    FromMaker {
        name: "Discord",
        names: &["discord"],
        url: "https://discord.com/api/download?platform=linux&format=deb",
        listed_as: None,
        vendor: "com.discord",
        kind: Kind::Chat,
        icon: "discord",
        // The app itself, which it fetches when it first opens, is most of it.
        download: 150,
        room: 500,
        made: Made::Fetched,
    },
    FromMaker {
        name: "Telegram",
        names: &["telegram", "telegram-desktop"],
        // No package: an archive with the program in it (`telegram.rs`).
        url: "https://telegram.org/dl/desktop/linux",
        listed_as: None,
        vendor: "org.telegram",
        kind: Kind::Chat,
        icon: "telegram",
        download: 93,
        room: 320,
        made: Made::Telegram,
    },
    FromMaker {
        name: "Brave",
        names: &["brave", "brave-browser"],
        url: "https://brave-browser-apt-release.s3.brave.com/dists/stable/main/binary-amd64/Packages",
        listed_as: Some("brave-browser"),
        vendor: "com.brave",
        kind: Kind::Browser,
        icon: "brave-browser",
        download: 153,
        room: 645,
        made: Made::Chromium,
    },
    FromMaker {
        name: "Microsoft Edge",
        names: &["edge", "microsoft-edge", "microsoft-edge-stable"],
        url: "https://packages.microsoft.com/repos/edge/dists/stable/main/binary-amd64/Packages",
        listed_as: Some("microsoft-edge-stable"),
        vendor: "com.microsoft",
        kind: Kind::Browser,
        icon: "microsoft-edge",
        download: 198,
        room: 845,
        made: Made::Chromium,
    },
    FromMaker {
        name: "Opera",
        names: &["opera", "opera-stable"],
        url: "https://deb.opera.com/opera-stable/dists/stable/non-free/binary-amd64/Packages",
        listed_as: Some("opera-stable"),
        vendor: "com.opera",
        kind: Kind::Browser,
        icon: "opera",
        download: 146,
        room: 620,
        made: Made::Chromium,
    },
    FromMaker {
        name: "Vivaldi",
        names: &["vivaldi", "vivaldi-stable"],
        url: "https://repo.vivaldi.com/archive/deb/dists/stable/main/binary-amd64/Packages",
        listed_as: Some("vivaldi-stable"),
        vendor: "com.vivaldi",
        kind: Kind::Browser,
        icon: "vivaldi",
        download: 137,
        room: 630,
        made: Made::Chromium,
    },
    FromMaker {
        name: "Element",
        names: &["element", "element-desktop"],
        url: "https://packages.element.io/debian/dists/default/main/binary-amd64/Packages",
        listed_as: Some("element-desktop"),
        vendor: "io.element",
        kind: Kind::Chat,
        icon: "element-desktop",
        download: 139,
        room: 635,
        made: Made::Element,
    },
    FromMaker {
        name: "Viber",
        names: &["viber"],
        url: "https://download.cdn.viber.com/cdn/desktop/Linux/viber.deb",
        listed_as: None,
        vendor: "com.viber",
        kind: Kind::Chat,
        icon: "viber",
        download: 142,
        room: 610,
        made: Made::Qt,
    },
    FromMaker {
        name: "Proton Mail",
        names: &["proton mail", "proton-mail", "protonmail"],
        url: "https://proton.me/download/mail/linux/ProtonMail-desktop-beta.deb",
        listed_as: None,
        vendor: "me.proton",
        kind: Kind::Mail,
        icon: "proton-mail",
        download: 89,
        room: 475,
        made: Made::Electron,
    },
    FromMaker {
        name: "1Password",
        names: &["1password", "onepassword"],
        url: "https://downloads.1password.com/linux/debian/amd64/dists/stable/main/binary-amd64/Packages",
        listed_as: Some("1password"),
        vendor: "com.1password",
        kind: Kind::Passwords,
        icon: "1password",
        download: 178,
        room: 780,
        made: Made::Electron,
    },
];

pub fn by_url(url: &str) -> Option<&'static FromMaker> {
    FROM_MAKER.iter().find(|m| m.url == url)
}

/// The newest package called `name` in a maker's list at `url`: its address and
/// checksum.
pub(crate) fn in_list(url: &str, list: &str, name: &str) -> Result<Source> {
    let (base, _) = url.split_once("/dists/").context("not the address of a list of packages")?;
    let list = PackageIndex::parse(list, base);
    let e = list.newest(name).with_context(|| format!("{name} is not in the list at {url}"))?;
    Ok(Source::Pinned { url: list.url_for(&e), sha256: e.sha256 })
}

impl FromMaker {
    /// How it is built, where that differs from `usual`.
    pub fn settings(&self, usual: &IngestConfig) -> IngestConfig {
        let mut cfg = IngestConfig {
            vendor_prefix: self.vendor.into(),
            display_name: Some(self.name.into()),
            network: true,
            fetches_itself: matches!(self.made, Made::Fetched | Made::Telegram),
            ..usual.clone()
        };
        match self.made {
            // Vivaldi does not look which of the two kinds of screen is there.
            Made::Chromium => cfg.args.push("--ozone-platform=wayland".into()),
            Made::Qt => {}
            // Iliada updates it.
            Made::Telegram => {
                cfg.args.push("-noupdate".into());
                // The program has its own Qt, which closes without these.
                cfg.include.push("xkb-data".into());
            }
            Made::Electron | Made::Fetched | Made::Element | Made::VsCode => {
                cfg.args.push("--ozone-platform=wayland".into());
                // There is no keyring in a sandbox; the app's folder is its own.
                cfg.args.push("--password-store=basic".into());
                if self.made == Made::Element {
                    cfg.args.push("--storage-mode=allow-plaintext".into());
                }
            }
        }
        // Nobody speaks to an editor or a music player. (Sound brings the
        // microphone with it for now, and Settings says so.)
        if !matches!(self.kind, Kind::Browser | Kind::Chat) {
            cfg.not_needed.push(Capability::Microphone);
        }
        // Calls: what these apps load for them is not seen from outside.
        let mut ask = |capability, purpose: &str| {
            cfg.permissions.push(PermissionRequest { capability, purpose: purpose.into() });
        };
        if self.kind == Kind::Chat {
            ask(Capability::Sound, "To play sound.");
            ask(Capability::Microphone, "To record sound.");
            ask(Capability::Camera, "To make video calls.");
            ask(Capability::ScreenCapture, INFERRED_PURPOSE);
        }
        if self.made == Made::Telegram {
            ask(Capability::Notifications, INFERRED_PURPOSE);
        }
        if self.kind == Kind::Developer {
            cfg.permissions.push(PermissionRequest {
                capability: Capability::Developer,
                purpose: iliada_bundle::DEVELOPER_PURPOSE.into(),
            });
            // ChatGPT says it is a browser and an office: a letter that is
            // opened must not go to it unless the person sends it there.
            cfg.not_offered_for = ["x-scheme-handler/http", "text/", "application/vnd."].map(String::from).into();
        }
        if self.made == Made::VsCode {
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
            let calls = cfg.permissions.iter().any(|p| p.capability == Capability::Camera);
            assert_eq!(calls, m.kind == Kind::Chat, "{}", m.name);
            let quiet = !matches!(m.kind, Kind::Browser | Kind::Chat);
            assert_eq!(cfg.not_needed.contains(&Capability::Microphone), quiet, "asks one thing: {}", m.name);
            assert_eq!(
                cfg.args.iter().any(|a| a == "--ozone-platform=wayland"),
                !matches!(m.made, Made::Qt | Made::Telegram),
                "it would not open: {}",
                m.name
            );
            assert_eq!(m.listed_as.is_some(), m.url.ends_with("/Packages"), "{}", m.name);
            let offered = |kind: &str| !cfg.not_offered_for.iter().any(|no| kind.starts_with(no));
            assert_eq!(offered("x-scheme-handler/https"), !asks, "{}", m.name);
            assert!(!asks || !offered("application/vnd.ms-excel"), "{}", m.name);
            let alone = cfg.args.iter().any(|a| a == "--force-disable-user-env");
            assert_eq!(alone, m.made == Made::VsCode, "it says the shell does not work: {}", m.name);
            assert!(offered("x-scheme-handler/codex") && offered("application/x-code-workspace"));
        }
        let chrome = FROM_MAKER[0].settings(&IngestConfig::default());
        assert_eq!(chrome.vendor_prefix, "org.debian", "it keeps its data");
        assert!(by_url("https://example.org/app.deb").is_none());
    }

    #[test]
    fn the_newest_package_is_taken_from_the_makers_list() {
        // As the makers write it: older versions too, in no order.
        let list = "Package: spotify-client\nVersion: 1:1.3.4.258\nDepends: libc6 (>= 2.39)\n\
            Filename: pool/non-free/s/spotify-client/spotify-client_1.3.4.258_amd64.deb\nSize: 179241028\nSHA256: aa\n\n\
            Package: spotify-client\nVersion: 1:1.3.4.90\nFilename: pool/last.deb\nSHA256: cc\n\n\
            Package: spotify-client-0.9.17\nVersion: 0.9.17.8\nFilename: pool/old.deb\nSHA256: bb\n";
        let m = FROM_MAKER.iter().find(|m| m.name == "Spotify").unwrap();
        let Ok(Source::Pinned { url, sha256 }) = in_list(m.url, list, m.listed_as.unwrap()) else {
            panic!("not found")
        };
        let pool = "https://repository.spotify.com/pool/non-free/s/spotify-client/";
        assert_eq!((url, sha256.as_str()), (format!("{pool}spotify-client_1.3.4.258_amd64.deb"), "aa"));
        assert!(in_list(m.url, list, "spotify").is_err());
        assert!(in_list("https://example.org/Packages", list, "spotify-client").is_err());
    }
}
