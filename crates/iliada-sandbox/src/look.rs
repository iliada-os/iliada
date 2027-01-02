//! The desktop's look, for apps: dark or light, which side the window
//! buttons are on, and its fonts.
//!
//! GTK apps ask the desktop portal or its settings service, and a sandboxed
//! app has neither, so it was white in dark mode with its close button on
//! the other side. It gets these few facts in small read-only files where
//! GTK and GLib look anyway, and nothing else of the desktop's settings.
//! They are read when an app starts.
//!
//! In the Mac-like style the apps' own window buttons are red, yellow and
//! green too, like those of Iliada's apps: see [`Look::dress`].

use std::path::{Path, PathBuf};

use crate::appdir::Folder;
use crate::browser::{self, Kind};

const GTK: [(&str, &str); 2] = [("gtk-3.0", include_str!("look/gtk3.css")), ("gtk-4.0", include_str!("look/gtk4.css"))];
const FIREFOX: &str = include_str!("look/firefox.css");
/// How a style sheet of Iliada's begins; any other is the app's own.
const OURS: &str = "/* Iliada:";

/// Where an app finds `gtk-3.0/settings.ini` and `gtk-4.0/settings.ini`
/// (first in its `XDG_CONFIG_DIRS`).
pub const GUEST_CONFIG: &str = "/run/iliada/config";
/// Where GLib's settings files look for the system's defaults.
pub const GUEST_DEFAULTS: &str = "/etc/glib-2.0/settings/defaults";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    pub dark: bool,
    /// As GTK writes it: `close,minimize,maximize:` is all on the left.
    pub buttons: String,
    /// They are red, yellow and green circles.
    pub mac: bool,
    /// The desktop's fonts, for text and for code. GNOME's own, which apps
    /// would ask for, are not installed.
    pub font: String,
    pub mono: String,
}

impl Look {
    /// The person's settings, then the system's (as COSMIC reads them).
    pub fn for_session() -> Option<Self> {
        let user = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Self::read(&[&user.join("cosmic"), Path::new("/run/current-system/sw/share/cosmic")])
    }

    /// `None` when no folder says whether it is dark: not a COSMIC desktop.
    fn read(folders: &[&Path]) -> Option<Self> {
        let key =
            |k: &str| folders.iter().find_map(|f| std::fs::read_to_string(f.join(k)).ok()?.trim().parse::<bool>().ok());
        let dark = key("com.system76.CosmicTheme.Mode/v1/is_dark")?;
        let tk = |k: &str, default| key(&format!("com.system76.CosmicTk/v1/{k}")).unwrap_or(default);
        let (minimize, maximize) = (tk("show_minimize", true), tk("show_maximize", true));
        let mut middle = Vec::new();
        middle.extend(minimize.then_some("minimize"));
        middle.extend(maximize.then_some("maximize"));
        let mac = tk("mac_window_buttons", false);
        let buttons = if mac {
            format!("{}:", [vec!["close"], middle].concat().join(","))
        } else {
            format!(":{}", [middle, vec!["close"]].concat().join(","))
        };
        let font = |k: &str, default: &str| {
            let file = format!("com.system76.CosmicTk/v1/{k}");
            let family = folders.iter().find_map(|f| family(&std::fs::read_to_string(f.join(&file)).ok()?));
            family.unwrap_or_else(|| default.to_owned())
        };
        // COSMIC's own fonts, when nobody chose others.
        Some(Self {
            dark,
            buttons,
            mac,
            font: font("interface_font", "Open Sans"),
            mono: font("monospace_font", "Noto Sans Mono"),
        })
    }

    /// The files' folder in `base`: where Iliada keeps files for the app
    /// (`appdir::host_files`), or its own data when it runs in a VM.
    pub fn dir(base: &Path) -> PathBuf {
        base.join(".cache/iliada/look")
    }

    /// Writes them for the app whose files are at `root`.
    pub fn write(&self, base: &Path, root: &Path) -> std::io::Result<()> {
        // LibreOffice picks its dark icons only when the portal says dark:
        // it would draw black icons on a dark window. It stays light.
        let dark = self.dark && !root.join("usr/lib/libreoffice").exists();
        let ini =
            format!("[Settings]\ngtk-application-prefer-dark-theme={dark}\ngtk-decoration-layout={}\n", self.buttons);
        for gtk in ["gtk-3.0", "gtk-4.0"] {
            Folder::make(base, &format!(".cache/iliada/look/config/{gtk}"))?.write("settings.ini", ini.as_bytes())?;
        }
        Folder::make(base, ".cache/iliada/look/config")?
            .write("firefox.css", if self.mac { FIREFOX } else { "" }.as_bytes())?;
        Folder::make(base, ".cache/iliada/look")?.write(
            "defaults",
            format!(
                "[org/gnome/desktop/interface]\ncolor-scheme='{}'\nfont-name='{font} 11'\ndocument-font-name='{font} 11'\n\
                 monospace-font-name='{} 11'\n\n[org/gnome/desktop/wm/preferences]\nbutton-layout='{}'\n",
                if dark { "prefer-dark" } else { "default" },
                self.mono,
                self.buttons,
                font = self.font,
            )
            .as_bytes(),
        )
    }

    /// Gives the app's own window buttons the desktop's look, before it
    /// starts. GTK has style sheets only in the app's home (`data`), and
    /// Chrome draws GTK's buttons only when its theme says so. `base` is
    /// where Iliada remembers that it did.
    pub fn dress(&self, data: &Path, base: &Path, app_id: &str) -> std::io::Result<()> {
        for (gtk, css) in GTK {
            let rel = format!(".config/{gtk}");
            if !self.mac && !data.join(&rel).exists() {
                continue;
            }
            let folder = Folder::make(data, &rel)?;
            let now = text(&folder, "gtk.css");
            match now {
                Some(t) if !t.starts_with(OURS) => {} // the app's or the person's
                _ if self.mac => folder.write("gtk.css", css.as_bytes())?,
                Some(_) => folder.remove("gtk.css")?,
                None => {}
            }
        }
        let profiles = match browser::kind(app_id) {
            Some(Kind::Chrome) => ".config/google-chrome",
            Some(Kind::Chromium) => ".config/chromium",
            _ => return Ok(()),
        };
        // A running Chrome writes its settings again when it closes.
        if data.join(profiles).join("SingletonLock").symlink_metadata().is_ok() {
            return Ok(());
        }
        let notes = Folder::make(base, ".cache/iliada/look")?;
        let dressed = text(&notes, "chrome-theme").is_some();
        if !self.mac && !dressed {
            return Ok(());
        }
        let mut names = vec!["Default".to_owned()];
        for e in std::fs::read_dir(data.join(profiles)).into_iter().flatten().flatten() {
            names.extend(e.file_name().into_string().ok().filter(|n| n.starts_with("Profile ")));
        }
        for name in names {
            let folder = Folder::make(data, &format!("{profiles}/{name}"))?;
            let now = text(&folder, "Preferences");
            if let Some(new) = chrome_theme(now.as_deref().unwrap_or("{}"), self.mac) {
                folder.write("Preferences", new.as_bytes())?;
            }
        }
        if self.mac { notes.write("chrome-theme", b"gtk\n") } else { notes.remove("chrome-theme") }
    }
}

fn text(folder: &Folder, name: &str) -> Option<String> {
    std::io::read_to_string(folder.open(name).ok()?).ok()
}

/// Chrome's settings with its "GTK" theme on, or off again. `None`: nothing
/// to change, as with a theme the person picked.
fn chrome_theme(preferences: &str, gtk: bool) -> Option<String> {
    let mut all: serde_json::Value = serde_json::from_str(preferences).ok().filter(serde_json::Value::is_object)?;
    let theme = &all["extensions"]["theme"];
    let picked = theme["id"].as_str().is_some_and(|id| !id.is_empty()) || !all["browser"]["theme"].is_null();
    let now = theme["system_theme"].as_i64();
    if gtk {
        if picked || now.is_some() {
            return None;
        }
        let fits = |v: &serde_json::Value| v.is_null() || v.is_object();
        if !fits(&all["extensions"]) || !fits(theme) {
            return None;
        }
        all["extensions"]["theme"]["system_theme"] = 1.into();
    } else {
        if now != Some(1) {
            return None;
        }
        all["extensions"]["theme"].as_object_mut()?.remove("system_theme");
    }
    Some(all.to_string())
}

/// The font's name in COSMIC's setting: `(family: "Open Sans", weight: …)`.
/// Only plain names: it goes into a settings file for the app.
fn family(setting: &str) -> Option<String> {
    let name = setting.split_once("family:")?.1.trim_start().strip_prefix('"')?.split_once('"')?.0.trim();
    let plain = |c: char| c.is_alphanumeric() || " -_.".contains(c);
    (!name.is_empty() && name.chars().all(plain)).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(dark: bool, buttons: &str) -> Look {
        Look {
            dark,
            buttons: buttons.into(),
            mac: buttons.ends_with(':'),
            font: "Open Sans".into(),
            mono: "Noto Sans Mono".into(),
        }
    }

    fn put(root: &Path, key: &str, value: &str) {
        let p = root.join(key);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, value).unwrap();
    }

    #[test]
    fn the_persons_settings_come_before_the_systems() {
        let (user, system) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let read = || Look::read(&[user.path(), system.path()]);
        assert_eq!(read(), None, "not a COSMIC desktop");
        put(system.path(), "com.system76.CosmicTheme.Mode/v1/is_dark", "true");
        assert_eq!(read(), Some(look(true, ":minimize,maximize,close")));
        put(system.path(), "com.system76.CosmicTk/v1/mac_window_buttons", "true");
        put(user.path(), "com.system76.CosmicTheme.Mode/v1/is_dark", "false\n");
        assert_eq!(read(), Some(look(false, "close,minimize,maximize:")));
        put(user.path(), "com.system76.CosmicTk/v1/show_minimize", "false");
        assert_eq!(read().unwrap().buttons, "close,maximize:");
        let font = "com.system76.CosmicTk/v1/interface_font";
        put(user.path(), font, "(\n    family: \"Noto Serif\",\n    weight: Normal,\n)");
        assert_eq!(read().unwrap().font, "Noto Serif");
        put(user.path(), font, "(family: \"x'\\n[a]\")");
        assert_eq!(read().unwrap().font, "Open Sans", "not a plain name");
    }

    #[test]
    fn the_files_say_dark_and_which_side() {
        let data = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let look = self::look(true, "close,minimize,maximize:");
        look.write(data.path(), root.path()).unwrap();
        let read = |f: &str| std::fs::read_to_string(Look::dir(data.path()).join(f)).unwrap();
        for gtk in ["gtk-3.0", "gtk-4.0"] {
            let ini = read(&format!("config/{gtk}/settings.ini"));
            assert!(ini.contains("prefer-dark-theme=true") && ini.contains("layout=close,minimize,maximize:"));
        }
        assert!(read("defaults").contains("color-scheme='prefer-dark'\nfont-name='Open Sans 11'\n"));
        // LibreOffice: light, with its buttons on the same side.
        std::fs::create_dir_all(root.path().join("usr/lib/libreoffice")).unwrap();
        look.write(data.path(), root.path()).unwrap();
        let ini = read("config/gtk-3.0/settings.ini");
        assert!(ini.contains("prefer-dark-theme=false") && ini.contains("layout=close,minimize,maximize:"));
    }

    #[test]
    fn gtk_apps_get_the_mac_buttons_and_lose_them_with_the_style() {
        let (data, base) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (mac, other) = (look(true, "close,minimize,maximize:"), look(true, ":minimize,maximize,close"));
        let css = |gtk: &str| std::fs::read_to_string(data.path().join(format!(".config/{gtk}/gtk.css"))).ok();
        let go = |l: &Look| l.dress(data.path(), base.path(), "org.gnome.Calculator").unwrap();
        go(&other);
        assert!(!data.path().join(".config").exists(), "nothing to do");
        go(&mac);
        for gtk in ["gtk-3.0", "gtk-4.0"] {
            assert!(css(gtk).is_some_and(|c| c.starts_with(OURS) && c.contains("#ff5f57")), "{gtk}");
            // Their own color is none, so that the signs in them show only
            // under the pointer: grey made of it was no button at all when
            // the window was not in front.
            assert!(!css(gtk).unwrap().contains("currentColor"), "{gtk}");
        }
        go(&other);
        assert_eq!((css("gtk-3.0"), css("gtk-4.0")), (None, None));
        // One that is not Iliada's stays as it is.
        put(data.path(), ".config/gtk-3.0/gtk.css", "button { color: red }");
        go(&mac);
        go(&other);
        assert_eq!(css("gtk-3.0").as_deref(), Some("button { color: red }"));
        // Firefox's sheet follows the style as well.
        let root = tempfile::tempdir().unwrap();
        let firefox = || std::fs::read_to_string(Look::dir(base.path()).join("config/firefox.css")).unwrap();
        mac.write(base.path(), root.path()).unwrap();
        assert!(firefox().contains("#ff5f57"));
        other.write(base.path(), root.path()).unwrap();
        assert_eq!(firefox(), "");
    }

    #[test]
    fn chrome_draws_the_buttons_of_the_style() {
        let (data, base) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (mac, other) = (look(true, "close,minimize,maximize:"), look(true, ":minimize,maximize,close"));
        let go = |l: &Look| l.dress(data.path(), base.path(), "org.debian.google-chrome-stable").unwrap();
        let file = |p: &str| format!(".config/google-chrome/{p}/Preferences");
        let theme = |p: &str| {
            let t = std::fs::read_to_string(data.path().join(file(p))).unwrap();
            serde_json::from_str::<serde_json::Value>(&t).unwrap()
        };
        go(&mac);
        assert_eq!(theme("Default")["extensions"]["theme"]["system_theme"], 1, "before its first start");
        // What else is there stays, and so does a theme the person picked.
        put(data.path(), &file("Default"), r#"{"a":1,"extensions":{"b":2}}"#);
        put(data.path(), &file("Profile 1"), r#"{"extensions":{"theme":{"id":"abc"}}}"#);
        put(data.path(), &file("Profile 2"), r#"{"extensions":{"theme":{"system_theme":0}}}"#);
        go(&mac);
        let default = serde_json::json!({ "a": 1, "extensions": { "b": 2, "theme": { "system_theme": 1 } } });
        assert_eq!(theme("Default"), default);
        assert!(theme("Profile 1")["extensions"]["theme"]["system_theme"].is_null());
        assert_eq!(theme("Profile 2")["extensions"]["theme"]["system_theme"], 0);
        // While it runs, it would only write over this.
        let lock = data.path().join(".config/google-chrome/SingletonLock");
        std::os::unix::fs::symlink("here-1", &lock).unwrap();
        go(&other);
        assert_eq!(theme("Default"), default);
        std::fs::remove_file(lock).unwrap();
        go(&other);
        assert_eq!(theme("Default"), serde_json::json!({ "a": 1, "extensions": { "b": 2, "theme": {} } }));
        assert_eq!(chrome_theme("not json", true), None);
        assert_eq!(chrome_theme(r#"{"extensions":[1]}"#, true), None);
    }
}
