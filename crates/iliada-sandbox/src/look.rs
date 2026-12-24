//! The desktop's look, for apps: dark or light, which side the window
//! buttons are on, and its fonts.
//!
//! GTK apps ask the desktop portal or its settings service, and a sandboxed
//! app has neither, so it was white in dark mode with its close button on
//! the other side. It gets these few facts in small read-only files where
//! GTK and GLib look anyway, and nothing else of the desktop's settings.
//! They are read when an app starts.

use std::path::{Path, PathBuf};

use crate::appdir::Folder;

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
        let buttons = if tk("mac_window_buttons", false) {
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
        Look { dark, buttons: buttons.into(), font: "Open Sans".into(), mono: "Noto Sans Mono".into() }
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
}
