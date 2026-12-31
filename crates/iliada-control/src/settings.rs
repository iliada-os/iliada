//! `iliada-control settings <what> …`: what the person would change in
//! Settings, for Homer (nix/intents/settings.toml). It writes what Settings
//! writes, so its pages show the change, and the desktop follows at once.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use iliada_types::cosmic::write_key;
use serde_json::Value;

use crate::files::fold;

const DOCK: &str = "com.system76.CosmicPanel.Dock";
const BAR: &str = "com.system76.CosmicPanel.Panel";
const CLOCK: &str = "com.system76.CosmicAppletTime";
const SIZES: [&str; 5] = ["XS", "S", "M", "L", "XL"];
const USAGE: &str = "usage: iliada-control settings style mac|classic|cosmic|iliada | accent <colour> | \
    icons colour|dark|<colour>|every-app|iliada-apps | icons keep|change <app> | \
    dock hide|show|small|medium|large|bigger|smaller | clock 12|24|seconds|no-seconds | \
    browsers | browser <name> | sounds | sound <name>";

/// The person's settings, and the system's behind them.
#[derive(Debug)]
pub struct Desk {
    /// `~/.config/cosmic`
    pub config: PathBuf,
    /// `/run/current-system/sw/share/cosmic`
    pub system: PathBuf,
    /// The launchers of the installed apps.
    pub launchers: PathBuf,
}

impl Desk {
    fn read(&self, id: &str, key: &str) -> Option<String> {
        let at = |root: &Path| std::fs::read_to_string(root.join(id).join("v1").join(key)).ok();
        at(&self.config).or_else(|| at(&self.system)).map(|v| v.trim().to_owned())
    }

    /// Where the apps are: the dock, or the taskbar of the Windows-like style.
    fn dock(&self) -> (&'static str, &'static str) {
        let taskbar = self.read("com.system76.CosmicPanel", "entries").is_some_and(|e| !e.contains("\"Dock\""));
        if taskbar { (BAR, "taskbar") } else { (DOCK, "dock") }
    }

    pub fn run(&self, args: &[String]) -> Result<String> {
        let all: Vec<&str> = args.iter().map(String::as_str).collect();
        match all.as_slice() {
            ["style", style] => theme(&["--apply", style]).map(|()| format!("The {} style is on.", style_name(style))),
            ["accent", "default"] => {
                theme(&["--accent", "default"]).map(|()| "The accent colour is the style's own now.".to_owned())
            }
            ["accent", colour] => theme(&["--accent", colour]).map(|()| format!("The accent colour is {colour} now.")),
            ["icons", how @ ("keep" | "change"), app] => {
                let app = done("iliada-theme", &["--icons", how, app])?;
                let now = if *how == "keep" { "keeps its own colours" } else { "changes with the others" };
                Ok(format!("The icon of {} {now} now.", app.trim()))
            }
            ["icons", how] => theme(&["--icons", how]).map(|()| icons_now(how)),
            ["dock", how] => self.change_dock(how),
            ["clock", how] => self.change_clock(how),
            ["browsers"] => Ok(lines(self.browsers().into_iter().map(|(name, _)| name).collect(), "no browser")),
            ["browser", name] => self.choose_browser(name),
            ["sounds"] => Ok(lines(outputs()?.into_iter().map(|(name, _)| name).collect(), "no sound output")),
            ["sound", name] => {
                let (name, id) = named(outputs()?, name).with_context(|| format!("no sound output called {name}"))?;
                done("pactl", &["set-default-sink", &id])?;
                Ok(format!("Sound comes from {name} now."))
            }
            _ => bail!(USAGE),
        }
    }

    fn change_dock(&self, how: &str) -> Result<String> {
        let (id, name) = self.dock();
        let set = |key: &str, value: &str| write_key(&self.config, id, 1, key, value);
        // As the switch in Settings does it: it leaves when a window needs
        // the room.
        if let "hide" | "show" = how {
            let hide = how == "hide";
            set("exclusive_zone", if hide { "false" } else { "true" })?;
            set("autohide", if hide { "OnOverlap" } else { "Never" })?;
            let now = if hide { "hides when a window needs the room" } else { "always shows" };
            return Ok(format!("The {name} {now} now."));
        }
        let now = self.read(id, "size").and_then(|s| SIZES.iter().position(|z| *z == s)).unwrap_or(2);
        let size = match how {
            "small" => 1,
            "medium" => 2,
            "large" => 3,
            "bigger" => now + 1,
            "smaller" if now == 0 => bail!("the {name} is as small as it gets"),
            "smaller" => now - 1,
            _ => bail!(USAGE),
        };
        let size = SIZES.get(size).with_context(|| format!("the {name} is as big as it gets"))?;
        set("size", size)?;
        Ok(format!("The {name} has another size now."))
    }

    fn change_clock(&self, how: &str) -> Result<String> {
        let (key, value, said) = match how {
            "24" => ("military_time", "true", "The clock counts 24 hours now."),
            "12" => ("military_time", "false", "The clock says AM and PM now."),
            "seconds" => ("show_seconds", "true", "The clock shows seconds now."),
            "no-seconds" => ("show_seconds", "false", "The clock shows no seconds now."),
            _ => bail!(USAGE),
        };
        write_key(&self.config, CLOCK, 1, key, value)?;
        Ok(said.into())
    }

    /// The installed browsers: name and launcher.
    fn browsers(&self) -> Vec<(String, String)> {
        let mut found = Vec::new();
        for e in std::fs::read_dir(&self.launchers).into_iter().flatten().flatten() {
            let text = std::fs::read_to_string(e.path()).unwrap_or_default();
            let of = |key: &str| text.lines().find_map(|l| l.strip_prefix(key));
            if let Some(name) = of("Name=")
                && of("MimeType=").is_some_and(|m| m.split(';').any(|m| m == "x-scheme-handler/https"))
            {
                found.push((name.to_owned(), e.file_name().to_string_lossy().into_owned()));
            }
        }
        found.sort();
        found
    }

    fn choose_browser(&self, name: &str) -> Result<String> {
        let (name, file) = named(self.browsers(), name).with_context(|| format!("no browser here is called {name}"))?;
        for kind in ["x-scheme-handler/http", "x-scheme-handler/https", "text/html", "application/xhtml+xml"] {
            done("xdg-mime", &["default", &file, kind])?;
        }
        Ok(format!("Links open in {name} now."))
    }
}

fn icons_now(how: &str) -> String {
    match how {
        "colour" => "The icons are in colour now.".into(),
        "dark" => "The icons are dark now, in light mode too.".into(),
        "every-app" => "The icons of every app are in one colour now.".into(),
        "iliada-apps" => "Only the icons of Iliada's apps are in one colour now.".into(),
        "accent" => "The icons have the accent colour now.".into(),
        colour => format!("The icons are {colour} now."),
    }
}

/// A style by the name Settings gives it.
fn style_name(id: &str) -> &str {
    match id {
        "mac" => "Mac",
        "classic" => "Classic",
        "cosmic" => "COSMIC",
        "iliada" => "Iliada",
        other => other,
    }
}

fn lines(names: Vec<String>, none: &str) -> String {
    if names.is_empty() { format!("There is {none}.") } else { names.join("\n") }
}

/// The one called `said`, or the only one with it in its name.
fn named(all: Vec<(String, String)>, said: &str) -> Option<(String, String)> {
    let said = fold(said);
    if let Some(same) = all.iter().find(|(name, _)| fold(name) == said) {
        return Some(same.clone());
    }
    let mut with = all.into_iter().filter(|(name, _)| !said.trim().is_empty() && fold(name).contains(&said));
    with.next().filter(|_| with.next().is_none())
}

fn done(program: &str, args: &[&str]) -> Result<String> {
    let out = std::process::Command::new(program).args(args).output().with_context(|| program.to_owned())?;
    ensure!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The styles and their colours are the Settings app's.
fn theme(args: &[&str]) -> Result<()> {
    done("iliada-theme", args).map(drop)
}

/// Speakers, headphones, a screen with sound: as Settings names them.
fn outputs() -> Result<Vec<(String, String)>> {
    outputs_in(&done("pactl", &["-f", "json", "list", "sinks"])?)
}

fn outputs_in(json: &str) -> Result<Vec<(String, String)>> {
    let all: Vec<Value> = serde_json::from_str(json)?;
    let text = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_owned();
    Ok(all.iter().map(|s| (text(s, "description"), text(s, "name"))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desk() -> (tempfile::TempDir, Desk) {
        let t = tempfile::tempdir().unwrap();
        let of = |n: &str| t.path().join(n);
        let desk = Desk { config: of("config"), system: of("system"), launchers: of("launchers") };
        write_key(&desk.system, DOCK, 1, "size", "L").unwrap();
        write_key(&desk.system, "com.system76.CosmicPanel", 1, "entries", "[\"Panel\", \"Dock\"]").unwrap();
        (t, desk)
    }

    fn go(desk: &Desk, args: &str) -> Result<String> {
        desk.run(&args.split(' ').map(str::to_owned).collect::<Vec<_>>())
    }

    #[test]
    fn the_dock_changes_like_in_settings() {
        let (_t, desk) = desk();
        go(&desk, "dock hide").unwrap();
        assert_eq!(desk.read(DOCK, "autohide").as_deref(), Some("OnOverlap"));
        assert_eq!(desk.read(DOCK, "exclusive_zone").as_deref(), Some("false"));
        go(&desk, "dock show").unwrap();
        assert_eq!(desk.read(DOCK, "autohide").as_deref(), Some("Never"));
        assert_eq!(desk.read(DOCK, "exclusive_zone").as_deref(), Some("true"));
        go(&desk, "dock bigger").unwrap();
        assert_eq!(desk.read(DOCK, "size").as_deref(), Some("XL"));
        assert!(go(&desk, "dock bigger").is_err());
        go(&desk, "dock smaller").unwrap();
        assert_eq!(desk.read(DOCK, "size").as_deref(), Some("L"));
        assert!(go(&desk, "dock sideways").is_err());
    }

    #[test]
    fn with_a_taskbar_the_taskbar_changes() {
        let (_t, desk) = desk();
        write_key(&desk.config, "com.system76.CosmicPanel", 1, "entries", "[\"Panel\"]").unwrap();
        assert!(go(&desk, "dock hide").unwrap().contains("taskbar"));
        assert_eq!(desk.read(BAR, "autohide").as_deref(), Some("OnOverlap"));
        assert_eq!(desk.read(DOCK, "autohide"), None);
    }

    #[test]
    fn the_clock_changes() {
        let (_t, desk) = desk();
        go(&desk, "clock 24").unwrap();
        go(&desk, "clock seconds").unwrap();
        assert_eq!(desk.read(CLOCK, "military_time").as_deref(), Some("true"));
        assert_eq!(desk.read(CLOCK, "show_seconds").as_deref(), Some("true"));
        assert!(go(&desk, "clock 13").is_err());
    }

    #[test]
    fn browsers_and_outputs_are_found_by_name() {
        let (_t, desk) = desk();
        std::fs::create_dir_all(&desk.launchers).unwrap();
        for (file, name, kinds) in [
            ("iliada-chrome.desktop", "Google Chrome", "text/html;x-scheme-handler/https;"),
            ("iliada-chromium.desktop", "Chromium", "x-scheme-handler/https;"),
            ("iliada-notes.desktop", "Notes", "text/plain;"),
        ] {
            let text = format!("[Desktop Entry]\nName={name}\nMimeType={kinds}\n");
            std::fs::write(desk.launchers.join(file), text).unwrap();
        }
        assert_eq!(go(&desk, "browsers").unwrap(), "Chromium\nGoogle Chrome");
        let file = |said: &str| named(desk.browsers(), said).map(|b| b.1);
        assert_eq!(file("chrome").as_deref(), Some("iliada-chrome.desktop"));
        assert_eq!(file("chrom"), None, "either of two");
        assert_eq!(file("notes"), None);
        assert_eq!(file(""), None);
        let sinks = r#"[{"name":"alsa.usb","description":"USB Headphones"},{"name":"hdmi","description":"Screen"}]"#;
        assert_eq!(named(outputs_in(sinks).unwrap(), "headphones").unwrap().1, "alsa.usb");
    }
}
