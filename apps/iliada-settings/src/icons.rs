//! How icons look (Settings, Style, Icons): in colour, always dark, or all
//! in one colour, where any app can keep its own colours.
//!
//! The one-colour icons are made on this computer from the dark ones, into
//! the person's own icon folder. An open app remembers the picture it read
//! from a file, for as long as it likes, so each look has a theme to itself:
//! there are many, and the one used longest ago makes room for a new look.
//! Apps find a theme only if its folder was there when they started:
//! nix/modules/desktop.nix makes them all at sign-in.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::style::Result;
use crate::tint::{Colour, tinted};

/// The one-colour themes (their index is in nix/modules/branding.nix).
pub const ONE: [&str; 16] = [
    "IliadaOneA",
    "IliadaOneB",
    "IliadaOneC",
    "IliadaOneD",
    "IliadaOneE",
    "IliadaOneF",
    "IliadaOneG",
    "IliadaOneH",
    "IliadaOneI",
    "IliadaOneJ",
    "IliadaOneK",
    "IliadaOneL",
    "IliadaOneM",
    "IliadaOneN",
    "IliadaOneO",
    "IliadaOneP",
];
/// In each of them: when it was last used, by count, and what is in it.
const USED: &str = "used";
/// The colours to choose from. "accent" follows the desktop's.
pub const COLOURS: [&str; 10] =
    ["accent", "blue", "indigo", "purple", "pink", "red", "orange", "yellow", "green", "graphite"];
/// Other makers' logos that come with Iliada, shown before their apps are
/// installed (nix/branding/maker-icons).
const MAKERS: [&str; 16] = [
    "1password",
    "brave-browser",
    "chatgpt",
    "cursor-editor",
    "discord",
    "element-desktop",
    "google-chrome",
    "microsoft-edge",
    "opera",
    "proton-mail",
    "signal-desktop",
    "spotify",
    "telegram",
    "viber",
    "vivaldi",
    "vscode",
];
/// From agora, but on every new computer (templates/default/apps.toml): to them
/// it is as much Iliada's as Files.
const COMES_WITH: [&str; 1] = ["iliada-org.debian.gnome-calculator"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Look {
    /// Bright in light mode, deep in dark mode.
    #[default]
    Colour,
    Dark,
    One,
}

impl Look {
    pub const ALL: [Look; 3] = [Look::Colour, Look::Dark, Look::One];

    fn id(self) -> &'static str {
        match self {
            Look::Colour => "colour",
            Look::Dark => "dark",
            Look::One => "one",
        }
    }
}

/// What the person chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub look: Look,
    /// One of [`COLOURS`], for [`Look::One`].
    pub colour: &'static str,
    /// Every app, or Iliada's own only: other makers' logos are theirs.
    pub every_app: bool,
    /// Icons that keep their own colours, by name.
    pub keep: BTreeSet<String>,
}

impl Default for Choice {
    fn default() -> Self {
        Choice { look: Look::Colour, colour: COLOURS[0], every_app: false, keep: BTreeSet::new() }
    }
}

impl Choice {
    /// From what [`Choice::to_text`] wrote. Whatever is missing or unknown
    /// is as it was at first.
    fn from_text(text: &str) -> Choice {
        let v: Value = serde_json::from_str(text).unwrap_or_default();
        let first = Choice::default();
        Choice {
            look: Look::ALL.into_iter().find(|l| v["look"] == l.id()).unwrap_or_default(),
            colour: COLOURS.into_iter().find(|c| v["colour"] == *c).unwrap_or(first.colour),
            every_app: v["every_app"].as_bool().unwrap_or(first.every_app),
            keep: v["keep"].as_array().into_iter().flatten().filter_map(|k| Some(k.as_str()?.to_owned())).collect(),
        }
    }

    fn to_text(&self) -> String {
        json!({ "look": self.look.id(), "colour": self.colour, "every_app": self.every_app, "keep": self.keep })
            .to_string()
    }

    /// Is this icon drawn in the one colour?
    pub fn covers(&self, icon: &str) -> bool {
        (self.every_app || is_iliadas(icon)) && !self.keep.contains(icon)
    }

    /// The words of `iliada-theme --icons`: "colour", "dark", a colour,
    /// "every-app" or "iliada-apps".
    pub fn say(&mut self, word: &str) -> bool {
        match word {
            "colour" | "color" => self.look = Look::Colour,
            "dark" => self.look = Look::Dark,
            "every-app" | "iliada-apps" => {
                self.look = Look::One;
                self.every_app = word == "every-app";
            }
            word => {
                let word = if let "grey" | "gray" = word { "graphite" } else { word };
                let Some(colour) = COLOURS.into_iter().find(|c| *c == word) else { return false };
                self.look = Look::One;
                self.colour = colour;
            }
        }
        true
    }
}

/// Iliada's own icon, or of an app that comes with it, not another maker's?
pub fn is_iliadas(icon: &str) -> bool {
    COMES_WITH.contains(&icon) || !icon.starts_with("iliada-") && !MAKERS.contains(&icon)
}

const FILE: &str = "org.iliada.Style/v1/icons";

pub fn choice(root: &Path) -> Choice {
    std::fs::read_to_string(root.join(FILE)).map(|t| Choice::from_text(&t)).unwrap_or_default()
}

pub(crate) fn save(root: &Path, choice: &Choice) -> Result<()> {
    Ok(iliada_types::cosmic::write_key(root, "org.iliada.Style", 1, "icons", &choice.to_text())?)
}

/// Where the icons come from and go to.
#[derive(Debug)]
pub struct Places {
    /// Iliada's dark icons.
    pub iliada: PathBuf,
    /// What `iliada-appd` wrote for the installed apps.
    pub apps: PathBuf,
    /// The person's own icon themes.
    pub own: PathBuf,
}

impl Places {
    pub fn of_this_person() -> Places {
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
        Places {
            iliada: "/run/current-system/sw/share/icons/IliadaDark/scalable/apps".into(),
            apps: "/var/lib/iliada-desktop/icons".into(),
            own: data.unwrap_or_else(|| ".local/share".into()).join("icons"),
        }
    }

    /// Every icon on Iliada's tile, by name.
    fn dark(&self) -> BTreeMap<String, String> {
        let mut all = pictures(&self.apps.join("IliadaDark/scalable/apps"));
        all.extend(pictures(&self.iliada));
        all
    }

    /// Every icon there is to choose about.
    pub fn names(&self) -> BTreeSet<String> {
        self.dark().into_keys().collect()
    }

    /// Put the one-colour icons in place; the theme they are in. `now` is
    /// the theme on the screen: it stays when nothing in it changes.
    pub fn make(&self, choice: &Choice, colour: Colour, now: Option<&str>) -> Result<&'static str> {
        std::fs::create_dir_all(&self.own)?;
        // Settings and the service for dark mode can both be here at once.
        let lock = std::fs::File::create(self.own.join(".iliada-one.lock"))?;
        lock.lock()?;
        let one = |name: &str, svg: &str| {
            // One that keeps its colours is here as well: an open app does
            // not look again for an icon it found somewhere else.
            choice.covers(name).then(|| tinted(svg, colour)).flatten().unwrap_or_else(|| svg.to_owned())
        };
        let dark = self.dark();
        // Files finds an app by its bundle's name, with the same picture.
        let bundles = pictures(&self.apps.join("app-bundles-dark")).into_iter().map(|(bundle, svg)| {
            let icon = dark.iter().find(|(_, s)| **s == svg).map_or("iliada-", |(name, _)| name);
            let made = one(icon, &svg);
            (bundle, made)
        });
        let bundles: BTreeMap<_, _> = bundles.collect();
        let icons: BTreeMap<_, _> = dark.iter().map(|(name, svg)| (name.clone(), one(name, svg))).collect();
        let folders = |theme: &str| {
            [("scalable/apps", &icons), ("app-bundles", &bundles)].map(|(f, all)| (self.own.join(theme).join(f), all))
        };

        let mut hasher = DefaultHasher::new();
        (&icons, &bundles).hash(&mut hasher);
        let look = hasher.finish();
        let is_here = |theme: &str| folders(theme).iter().all(|(folder, all)| pictures(folder) == **all);

        let now = ONE.into_iter().find(|t| now == Some(*t));
        let used = ONE.map(|theme| (self.used(theme), theme));
        let last = used.iter().filter_map(|(used, _)| Some(used.as_ref()?.0)).max().unwrap_or(0);
        let had = now.into_iter().chain(used.iter().filter(|(u, _)| u.is_some_and(|u| u.1 == look)).map(|(_, t)| *t));
        let theme = if let Some(had) = had.into_iter().find(|t| is_here(t)) {
            had
        } else {
            // Never the one on the screen; one never used comes first.
            let free = used.iter().filter(|(_, t)| Some(*t) != now).min_by_key(|(u, _)| u.map_or(0, |u| u.0));
            let theme = free.map_or(ONE[0], |(_, t)| *t);
            // Unfinished, it is nobody's look.
            let _ = std::fs::remove_file(self.own.join(theme).join(USED));
            for (folder, all) in folders(theme) {
                std::fs::create_dir_all(&folder)?;
                for name in pictures(&folder).into_keys().filter(|n| !all.contains_key(n)) {
                    std::fs::remove_file(folder.join(format!("{name}.svg")))?;
                }
                for (name, svg) in all {
                    std::fs::write(folder.join(format!("{name}.svg")), svg)?;
                }
            }
            theme
        };
        std::fs::write(self.own.join(theme).join(USED), format!("{} {look}", last + 1))?;
        Ok(theme)
    }

    fn used(&self, theme: &str) -> Option<(u64, u64)> {
        let text = std::fs::read_to_string(self.own.join(theme).join(USED)).ok()?;
        let (when, look) = text.split_once(' ')?;
        Some((when.parse().ok()?, look.parse().ok()?))
    }
}

/// The SVGs in a folder, by name without ".svg".
fn pictures(folder: &Path) -> BTreeMap<String, String> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path());
    files
        .filter(|p| p.extension().is_some_and(|e| e == "svg"))
        .filter_map(|p| Some((p.file_stem()?.to_str()?.to_owned(), std::fs::read_to_string(&p).ok()?)))
        .collect()
}

/// An app in the list where each can keep its colours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub name: String,
    /// Its names in English and in Greek: both are understood.
    names: [String; 2],
    pub icon: String,
}

/// The apps on this computer whose icons can be in one colour, by name.
pub fn apps() -> Vec<App> {
    let known = Places::of_this_person().names();
    let found = iliada_search::apps::load(&iliada_search::apps::entry_dirs(), &[]).into_iter().filter_map(|a| {
        let Some(iliada_search::Icon::Name(icon)) = &a.icon else { return None };
        known.contains(icon).then(|| App {
            name: a.shown_name().to_owned(),
            names: [a.name.clone(), a.name_el.clone()],
            icon: icon.clone(),
        })
    });
    listed(found.collect())
}

/// By name, and each icon once: the switch is for the icon.
fn listed(mut apps: Vec<App>) -> Vec<App> {
    let mut seen = BTreeSet::new();
    apps.retain(|a| seen.insert(a.icon.clone()));
    apps.sort_by_key(|a| crate::plain(&a.name));
    apps
}

/// The app someone means: its name, or the only one with these words in it.
pub fn named<'a>(apps: &'a [App], said: &str) -> Option<&'a App> {
    let said = crate::plain(said.trim());
    if said.is_empty() {
        return None;
    }
    let called = |a: &App, fits: &dyn Fn(&str) -> bool| a.names.iter().any(|n| fits(&crate::plain(n)));
    let same = apps.iter().find(|a| called(a, &|n| n == said));
    same.or_else(|| {
        let mut with = apps.iter().filter(|a| called(a, &|n| n.contains(&said)));
        with.next().filter(|_| with.next().is_none())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORANGE: Colour = [1.0, 0.55, 0.1];

    fn places(name: &str) -> (PathBuf, Places) {
        let dir = std::env::temp_dir().join(format!("iliada-icons-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let places = Places {
            iliada: concat!(env!("CARGO_MANIFEST_DIR"), "/../../nix/branding/dark-icons").into(),
            apps: dir.join("apps"),
            own: dir.join("own"),
        };
        let tile = std::fs::read_to_string(places.iliada.join("vscode.svg")).unwrap().replace("256 256", "256  256");
        for at in [
            "IliadaDark/scalable/apps/iliada-org.vlc.svg",
            "app-bundles-dark/VLC.app.svg",
            "IliadaDark/scalable/apps/iliada-org.debian.gnome-calculator.svg",
        ] {
            let at = places.apps.join(at);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            // Each app has its own picture: a bundle finds its icon by it.
            let of_calculator = at.to_string_lossy().contains("calculator");
            let tile = if of_calculator { tile.replace("256  256", "256   256") } else { tile.clone() };
            std::fs::write(at, tile).unwrap();
        }
        (dir, places)
    }

    #[test]
    fn a_choice_is_remembered() {
        let mut c = Choice { every_app: true, ..Choice::default() };
        c.keep.insert("google-chrome".into());
        assert!(c.say("orange"));
        assert_eq!((c.look, c.colour), (Look::One, "orange"));
        assert_eq!(Choice::from_text(&c.to_text()), c);
        // Colour again, and the rest is there for the next time.
        assert!(c.say("colour"));
        assert_eq!((c.look, c.colour, c.every_app), (Look::Colour, "orange", true));
        assert!(c.say("gray") && c.colour == "graphite");
        assert!(!c.say("sparkly"));
        for broken in ["", "{", "[]", r#"{"look":7,"colour":"sparkly","keep":[1]}"#] {
            assert_eq!(Choice::from_text(broken), Choice::default(), "{broken}");
        }
    }

    #[test]
    fn iliadas_apps_are_orange_and_chrome_is_not() {
        let (dir, places) = places("covers");
        let mut c = Choice::default();
        c.say("orange");
        let read = |theme: &str, at: &str| std::fs::read_to_string(places.own.join(theme).join(at)).unwrap();
        let is_one = |svg: &str| svg.contains("url(#one)");

        let theme = places.make(&c, ORANGE, Some("IliadaDark")).unwrap();
        // Calculator comes from agora, and with every new computer.
        for ours in ["com.system76.CosmicFiles", "iliada-org.debian.gnome-calculator"] {
            assert!(is_one(&read(theme, &format!("scalable/apps/{ours}.svg"))), "{ours}");
        }
        for other in ["scalable/apps/google-chrome.svg", "scalable/apps/iliada-org.vlc.svg", "app-bundles/VLC.app.svg"]
        {
            assert!(!is_one(&read(theme, other)), "{other} is another maker's");
        }

        // Every app but one, and one of ours that keeps its colours.
        c.every_app = true;
        c.keep.extend(["google-chrome".to_owned(), "org.iliada.Agora".to_owned()]);
        let next = places.make(&c, ORANGE, Some(theme)).unwrap();
        for (icon, one) in [
            ("scalable/apps/iliada-org.vlc.svg", true),
            ("app-bundles/VLC.app.svg", true),
            ("scalable/apps/google-chrome.svg", false),
            ("scalable/apps/org.iliada.Agora.svg", false),
        ] {
            assert_eq!(is_one(&read(next, icon)), one, "{icon}");
        }
        // VLC keeps its own in Files too.
        c.keep.insert("iliada-org.vlc".into());
        let theme = places.make(&c, ORANGE, Some(next)).unwrap();
        assert!(!is_one(&read(theme, "app-bundles/VLC.app.svg")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// It had GNOME's Text Editor too: a second one, next to Iliada's.
    #[test]
    fn a_new_computer_gets_the_apps_known_here_and_no_other() {
        let list = concat!(env!("CARGO_MANIFEST_DIR"), "/../../templates/default/apps.toml");
        let list = std::fs::read_to_string(list).unwrap();
        let from = |line: &str| Some(line.strip_prefix("debian = \"")?.trim_end_matches('"').to_owned());
        let apps: Vec<String> = list.lines().filter_map(from).map(|p| format!("iliada-org.debian.{p}")).collect();
        assert_eq!(apps, COMES_WITH);
        assert!(!list.lines().any(|l| l.starts_with("url")), "a maker's own app comes with no computer");
    }

    /// Open apps keep the pictures they read: in blue after graphite, orange
    /// and green, the dock showed green again. A theme they know shows the
    /// same look as before, or was not used for long; and without a change
    /// nothing on the screen moves.
    #[test]
    fn each_look_has_a_theme_to_itself() {
        let (dir, places) = places("turns");
        let mut c = Choice::default();
        c.say("orange");
        let first = places.make(&c, ORANGE, None).unwrap();
        assert_eq!(places.make(&c, ORANGE, Some(first)).unwrap(), first);
        let second = places.make(&c, [0.2, 0.5, 1.0], Some(first)).unwrap();
        assert_ne!(second, first);

        // An app that is gone leaves no icon, a new one gets one.
        std::fs::remove_file(places.apps.join("IliadaDark/scalable/apps/iliada-org.vlc.svg")).unwrap();
        let mut now = places.make(&c, ORANGE, Some(second)).unwrap();
        assert!(now != first && now != second);
        assert!(!places.own.join(now).join("scalable/apps/iliada-org.vlc.svg").exists());

        // Every look of the last while has its own, and is found again.
        let colour = |i: usize| [i as f32 / 40.0, 0.5, 0.5];
        let mut looks = vec![];
        for i in 0..40 {
            let next = places.make(&c, colour(i), Some(now)).unwrap();
            assert_ne!(next, now);
            looks.push(next);
            now = next;
            let lately = &looks[looks.len().saturating_sub(ONE.len())..];
            assert_eq!(lately.iter().collect::<BTreeSet<_>>().len(), lately.len(), "{lately:?}");
        }
        assert_eq!(places.make(&c, colour(30), Some(now)).unwrap(), looks[30]);
        // Used just now, so it is not the next to make room.
        for i in 40..50 {
            now = places.make(&c, colour(i), Some(now)).unwrap();
            assert_ne!(now, looks[30]);
        }
        // One that someone emptied is made again.
        std::fs::remove_file(places.own.join(looks[30]).join("scalable/apps/vscode.svg")).unwrap();
        let again = places.make(&c, colour(30), Some(now)).unwrap();
        assert!(places.own.join(again).join("scalable/apps/vscode.svg").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_app_is_found_by_name() {
        let app =
            |name: &str, icon: &str| App { name: name.into(), names: [name.into(), String::new()], icon: icon.into() };
        let apps = listed(vec![
            App { names: ["Files".into(), "Αρχεία".into()], ..app("Αρχεία", "files") },
            app("Google Chrome", "iliada-com.google.Chrome"),
            app("Chromium", "iliada-org.chromium"),
            app("Google Chrome again", "iliada-com.google.Chrome"),
        ]);
        assert_eq!(apps.len(), 3, "each icon once");
        assert_eq!(named(&apps, "chrome").unwrap().name, "Google Chrome");
        assert_eq!(named(&apps, "αρχεια").unwrap().icon, "files");
        assert_eq!(named(&apps, "Files").unwrap().icon, "files", "in English on a Greek computer");
        assert_eq!(named(&apps, "chrom"), None, "two have it");
        assert_eq!(named(&apps, " "), None);
    }
}
