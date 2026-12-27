//! The line between the person's own browser and Homer.
//!
//! A sandboxed browser has no way to the service that Homer uses apps
//! through. When the person has the "Homer for Iliada" extension, the
//! browser starts `iliada-browser-bridge` for it (native messaging), and
//! that talks over a socket in a folder made here for this browser alone:
//! `$XDG_RUNTIME_DIR/iliada/browsers/<app>`, which `iliada-control` listens
//! in. The browser sees it read-only: it cannot say that it is another app.

use std::io;
use std::path::{Path, PathBuf};

use crate::appdir::Folder;

/// Where the browser finds the folder.
pub const GUEST_LINE: &str = "/run/user/app/homer";
/// The name the extension asks for.
pub const HOST: &str = "org.iliada.homer";
/// The extension, in Chrome (from the key in its manifest) and in Firefox.
pub const CHROME_ID: &str = "clblkkbhiijonneajefflgcfbeolpgop";
pub const FIREFOX_ID: &str = "homer@iliada-os.com";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Chrome,
    Chromium,
    Firefox,
}

/// Which browser an app is, of those the extension is made for.
pub fn kind(app_id: &str) -> Option<Kind> {
    let id = app_id.to_lowercase();
    if id.contains("google-chrome") {
        Some(Kind::Chrome)
    } else if id.contains("chromium") {
        Some(Kind::Chromium)
    } else if id.contains("firefox") {
        Some(Kind::Firefox)
    } else {
        None
    }
}

/// What the browser reads to know the helper: only our extension may start it.
fn manifest(kind: Kind) -> String {
    let (key, who) = match kind {
        Kind::Firefox => ("allowed_extensions", FIREFOX_ID.to_owned()),
        _ => ("allowed_origins", format!("chrome-extension://{CHROME_ID}/")),
    };
    let mut m = serde_json::json!({
        "name": HOST,
        "description": "Homer, the assistant of this Iliada computer",
        "path": format!("{GUEST_LINE}/bridge"),
        "type": "stdio",
    });
    m[key] = serde_json::json!([who]);
    m.to_string()
}

/// Where this browser looks for such helpers, in its own home.
fn manifest_folders(kind: Kind, data: &Path) -> Vec<&'static str> {
    match kind {
        Kind::Chrome => vec![".config/google-chrome/NativeMessagingHosts"],
        Kind::Chromium => vec![".config/chromium/NativeMessagingHosts"],
        // A Firefox that finds ~/.mozilla keeps its profile there, and a
        // newer one without it in ~/.config: making the first would hide
        // the person's profile from the second.
        Kind::Firefox if data.join(".mozilla").is_dir() => {
            vec![".mozilla/native-messaging-hosts", ".config/mozilla/native-messaging-hosts"]
        }
        Kind::Firefox => vec![".config/mozilla/native-messaging-hosts"],
    }
}

/// Makes the folder for this browser and tells the browser about the
/// helper. Gives back the folder, to be bound at [`GUEST_LINE`].
///
/// `add`: the signed extension, when the person said that Homer may use this
/// browser. Chrome installs it by itself, so it is never there unasked, and
/// goes when they change their mind.
pub fn prepare(
    runtime: &Path,
    data: &Path,
    app_id: &str,
    name: &str,
    bridge: &Path,
    add: Option<&Path>,
) -> io::Result<Option<PathBuf>> {
    let Some(kind) = kind(app_id) else { return Ok(None) };
    let browsers = runtime.join("iliada/browsers");
    std::fs::create_dir_all(&browsers)?;
    let line = Folder::make(&browsers, app_id)?;
    line.write("name", name.as_bytes())?;
    // The app's own libraries come first in its sandbox (LD_LIBRARY_PATH);
    // the helper is Iliada's and brings its own.
    let script = format!("#!/bin/sh\nunset LD_LIBRARY_PATH\nexec '{}'\n", bridge.display());
    line.write("bridge", script.as_bytes())?;
    let dir = browsers.join(app_id);
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.join("bridge"), std::fs::Permissions::from_mode(0o755))?;
    }
    for folder in manifest_folders(kind, data) {
        Folder::make(data, folder)?.write(&format!("{HOST}.json"), manifest(kind).as_bytes())?;
    }
    let extensions = Folder::make(&line_path(&browsers, app_id), "extensions")?;
    extensions.clear()?;
    if let Some(crx) = add.filter(|_| kind != Kind::Firefox) {
        let said = serde_json::json!({ "external_crx": crx, "external_version": version() }).to_string();
        extensions.write(&format!("{CHROME_ID}.json"), said.as_bytes())?;
    }
    Ok(Some(dir))
}

fn line_path(browsers: &Path, app_id: &str) -> PathBuf {
    browsers.join(app_id)
}

/// The version of the extension that comes with this release.
fn version() -> String {
    let m = include_str!("../../iliada-control/extension/manifest.json");
    let m: serde_json::Value = serde_json::from_str(m).unwrap_or_default();
    m["version"].as_str().unwrap_or_default().to_owned()
}

/// Where a browser looks for extensions that came with the computer.
pub fn extensions_folder(app_id: &str) -> Option<&'static str> {
    match kind(app_id)? {
        Kind::Chrome => Some("opt/google/chrome/extensions"),
        Kind::Chromium => Some("usr/share/chromium/extensions"),
        Kind::Firefox => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_extension_is_added_only_after_a_yes() {
        let t = tempfile::tempdir().unwrap();
        for d in ["run", "data"] {
            std::fs::create_dir_all(t.path().join(d)).unwrap();
        }
        let go = |app: &str, add: Option<&Path>| {
            let dir = prepare(&t.path().join("run"), &t.path().join("data"), app, "B", Path::new("/b"), add);
            std::fs::read_to_string(dir.unwrap().unwrap().join("extensions").join(format!("{CHROME_ID}.json"))).ok()
        };
        let crx = Some(Path::new("/nix/store/x/homer.crx"));
        assert_eq!(go("org.debian.google-chrome", None), None);
        let said = go("org.debian.google-chrome", crx).unwrap();
        assert!(said.contains("/nix/store/x/homer.crx") && said.contains(&version()), "{said}");
        assert_eq!(go("org.debian.google-chrome", None), None, "gone after a no");
        assert_eq!(go("org.mozilla.firefox", crx), None);
    }

    /// The signed file is made by scripts/pack-extension.mjs.
    #[test]
    fn the_signed_extension_is_the_one_in_the_sources() {
        let crx: &[u8] = include_bytes!("../../iliada-control/extension/homer.crx");
        let sources: [&[u8]; 4] = [
            include_bytes!("../../iliada-control/extension/manifest.json"),
            include_bytes!("../../iliada-control/extension/background.js"),
            include_bytes!("../../iliada-control/extension/homer.js"),
            include_bytes!("../../iliada-control/src/page.js"),
        ];
        for s in sources {
            assert!(crx.windows(s.len()).any(|w| w == s), "run scripts/pack-extension.mjs");
        }
    }

    fn made(app: &str, before: &[&str]) -> (tempfile::TempDir, Option<PathBuf>) {
        let t = tempfile::tempdir().unwrap();
        for d in ["run", "data"].iter().chain(before) {
            std::fs::create_dir_all(t.path().join(d)).unwrap();
        }
        let r = prepare(
            &t.path().join("run"),
            &t.path().join("data"),
            app,
            "Browser",
            Path::new("/nix/store/x/bridge"),
            None,
        );
        (t, r.unwrap())
    }

    #[test]
    fn each_browser_learns_where_the_helper_is() {
        for (app, file, who) in [
            ("org.debian.google-chrome", ".config/google-chrome/NativeMessagingHosts", CHROME_ID),
            ("org.debian.chromium", ".config/chromium/NativeMessagingHosts", CHROME_ID),
            ("org.mozilla.firefox", ".config/mozilla/native-messaging-hosts", FIREFOX_ID),
        ] {
            let (t, dir) = made(app, &[]);
            let m = std::fs::read_to_string(t.path().join("data").join(file).join("org.iliada.homer.json")).unwrap();
            assert!(m.contains(who) && m.contains("/run/user/app/homer/bridge"), "{app}: {m}");
            let dir = dir.unwrap();
            assert_eq!(dir, t.path().join("run/iliada/browsers").join(app));
            assert_eq!(std::fs::read_to_string(dir.join("name")).unwrap(), "Browser");
        }
        assert!(made("org.debian.gimp", &[]).1.is_none());
    }

    #[test]
    fn firefox_keeps_its_profile_where_it_was() {
        let (t, _) = made("org.mozilla.firefox", &[]);
        assert!(!t.path().join("data/.mozilla").exists(), "would hide a profile in ~/.config");
        let (t, _) = made("org.mozilla.firefox", &["data/.mozilla/firefox"]);
        assert!(t.path().join("data/.mozilla/native-messaging-hosts/org.iliada.homer.json").exists());
    }

    #[test]
    fn a_link_the_browser_left_is_not_followed() {
        let t = tempfile::tempdir().unwrap();
        for d in ["run", "data/.config", "elsewhere"] {
            std::fs::create_dir_all(t.path().join(d)).unwrap();
        }
        std::os::unix::fs::symlink(t.path().join("elsewhere"), t.path().join("data/.config/google-chrome")).unwrap();
        prepare(
            &t.path().join("run"),
            &t.path().join("data"),
            "org.debian.google-chrome",
            "Chrome",
            Path::new("/b"),
            None,
        )
        .unwrap();
        assert_eq!(std::fs::read_dir(t.path().join("elsewhere")).unwrap().count(), 0);
    }

    #[test]
    fn the_extension_and_its_helper_know_each_other() {
        let m: serde_json::Value =
            serde_json::from_str(include_str!("../../iliada-control/extension/manifest.json")).unwrap();
        assert_eq!(m["browser_specific_settings"]["gecko"]["id"], FIREFOX_ID);
        assert_eq!(m["incognito"], "not_allowed");
        assert_eq!(CHROME_ID.len(), 32);
        assert!(include_str!("../../iliada-control/extension/background.js").contains(HOST));
    }
}
