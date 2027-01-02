//! Iliada's styles: whole looks a person picks in Settings → Style. A style
//! is the look only: colours and frosted glass (light and dark), the top bar
//! and dock layout, and a wallpaper. Behaviour (what the maximise button
//! does, gestures, shortcuts) are separate settings.
//!
//! Themes are written with COSMIC's own theme code, the way Settings →
//! Appearance does; the panel and wallpaper settings are written as the RON
//! files cosmic-config itself writes, in place (atomically), so the running
//! desktop picks every change up at once.

use std::path::{Path, PathBuf};

use cosmic::cosmic_config::{Config, CosmicConfigEntry};
use cosmic::cosmic_theme::palette::color_difference::Wcag21RelativeContrast;
use cosmic::cosmic_theme::palette::{Srgb, Srgba};
use cosmic::cosmic_theme::{
    DARK_THEME_BUILDER_ID, DARK_THEME_ID, LIGHT_THEME_BUILDER_ID, LIGHT_THEME_ID, THEME_MODE_ID, Theme, ThemeBuilder,
    ThemeMode,
};

use crate::icons;

/// Where Iliada installs its wallpapers (through /run/current-system, so a
/// saved path survives updates).
pub const WALLPAPERS: &str = "/run/current-system/sw/share/backgrounds";

/// One of Iliada's looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Calm neutral greys with Iliada's bronze as the accent.
    Iliada,
    /// COSMIC as System76 ships it.
    Cosmic,
    /// Familiar from Windows: a taskbar at the bottom, a clear blue accent.
    Classic,
    /// Familiar from macOS, and the default: a top bar and a dock of
    /// frosted glass, solid windows with a thin grey edge, a blue accent.
    Mac,
}

/// The top bar's applets at its right end, in every style. COSMIC's tiling
/// switch is left out, as on a Mac: tiling stays in Settings and on Super+Y.
const STATUS_APPLETS: &[&str] = &[
    "com.system76.CosmicAppletInputSources",
    "com.system76.CosmicAppletA11y",
    "com.system76.CosmicAppletStatusArea",
    "com.system76.CosmicAppletAudio",
    "com.system76.CosmicAppletBluetooth",
    "com.system76.CosmicAppletNetwork",
    "com.system76.CosmicAppletBattery",
    "com.system76.CosmicAppletPower",
    "org.iliada.NotificationCenterApplet",
];

/// COSMIC's dock: Search, workspaces, the app library, apps, minimised windows.
const DOCK: &[&str] = &[
    "com.system76.CosmicPanelLauncherButton",
    "com.system76.CosmicPanelWorkspacesButton",
    "com.system76.CosmicPanelAppButton",
    "com.system76.CosmicAppList",
    "com.system76.CosmicAppletMinimize",
];

/// Where the panels go and what is in them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Panels in use: "Panel" (the bar) and "Dock".
    pub entries: Vec<&'static str>,
    /// "Top" or "Bottom".
    pub bar_anchor: &'static str,
    /// COSMIC's panel size: XS, S, M, L, XL.
    pub bar_size: &'static str,
    pub bar_start: Vec<&'static str>,
    pub bar_center: Vec<&'static str>,
    pub bar_end: Vec<&'static str>,
    pub dock: Vec<&'static str>,
    /// Window buttons as red, yellow and green circles on the left.
    pub mac_window_buttons: bool,
}

impl Style {
    /// The style of everyone who has not picked one.
    pub const DEFAULT: Style = Style::Mac;

    /// In the order Settings shows them: the default first.
    pub const ALL: [Style; 4] = [Style::Mac, Style::Iliada, Style::Classic, Style::Cosmic];

    pub fn id(self) -> &'static str {
        match self {
            Style::Iliada => "iliada",
            Style::Cosmic => "cosmic",
            Style::Classic => "classic",
            Style::Mac => "mac",
        }
    }

    pub fn from_id(id: &str) -> Option<Style> {
        Style::ALL.into_iter().find(|s| s.id() == id)
    }

    pub fn dark(self) -> ThemeBuilder {
        let b = ThemeBuilder::dark();
        self.finish(
            match self {
                Style::Iliada => b.accent(rgb(0xD6A257)),
                Style::Cosmic => return b,
                Style::Classic => b.accent(rgb(0x4CA0E0)).bg_color(rgba(0x202020)),
                Style::Mac => b.accent(rgb(0x0A84FF)).bg_color(rgba(0x121212)),
            },
            0x4A4A4A,
        )
    }

    pub fn light(self) -> ThemeBuilder {
        let b = ThemeBuilder::light();
        self.finish(
            match self {
                Style::Iliada => b.accent(rgb(0x9A5F1C)),
                Style::Cosmic => return b,
                Style::Classic => b.accent(rgb(0x0067C0)).bg_color(rgba(0xF3F3F3)),
                Style::Mac => b.accent(rgb(0x007AFF)).bg_color(rgba(0xECECEC)),
            },
            0xB4B4B4,
        )
    }

    /// The outline of the window in use: the accent colour, or in the
    /// Mac-like style a thin line in `edge`, a grey. Frosted glass (the
    /// desktop blurred behind the bar, dock and menus) only in the Mac-like
    /// style, whose look it is. Windows are solid in every style: calmer,
    /// and easier to read.
    fn finish(self, mut b: ThemeBuilder, edge: u32) -> ThemeBuilder {
        let mac = self == Style::Mac;
        if mac {
            b.window_hint = Some(rgb(edge));
            b.active_hint = 1;
        } else {
            b.window_hint = b.accent;
        }
        b.frosted_panel = mac;
        b.frosted_applets = mac;
        b.frosted_system_interface = mac;
        b.frosted_windows = false;
        b
    }

    pub fn layout(self) -> Layout {
        let iliada = Layout {
            entries: vec!["Panel", "Dock"],
            bar_anchor: "Top",
            bar_size: "XS",
            bar_start: vec!["com.system76.CosmicPanelWorkspacesButton", "com.system76.CosmicPanelAppButton"],
            bar_center: vec![],
            bar_end: STATUS_APPLETS.to_vec(),
            dock: DOCK.to_vec(),
            mac_window_buttons: false,
        };
        match self {
            Style::Iliada | Style::Cosmic => iliada,
            // One taskbar: the app library, Search and the apps in the middle
            // (where Windows has them), status and the clock at the right.
            Style::Classic => Layout {
                entries: vec!["Panel"],
                bar_anchor: "Bottom",
                bar_size: "M",
                bar_start: vec![],
                bar_center: vec![
                    "com.system76.CosmicPanelAppButton",
                    "com.system76.CosmicPanelLauncherButton",
                    "com.system76.CosmicAppList",
                ],
                bar_end: STATUS_APPLETS.to_vec(),
                dock: DOCK.to_vec(),
                mac_window_buttons: false,
            },
            // Search in the bar (by the clock); the dock holds the app library
            // and the apps.
            Style::Mac => Layout {
                bar_start: vec!["com.system76.CosmicPanelWorkspacesButton"],
                bar_end: std::iter::once("com.system76.CosmicPanelLauncherButton")
                    .chain(STATUS_APPLETS.iter().copied())
                    .collect(),
                dock: vec![
                    "com.system76.CosmicPanelAppButton",
                    "com.system76.CosmicAppList",
                    "com.system76.CosmicAppletMinimize",
                ],
                mac_window_buttons: true,
                ..iliada
            },
        }
    }

    /// The style's wallpaper, under [`WALLPAPERS`].
    pub fn wallpaper(self) -> &'static str {
        match self {
            Style::Iliada => "iliada/calm-sea.png",
            Style::Cosmic => "cosmic/orion_nebula_nasa_heic0601a.jpg",
            Style::Classic => "iliada/ribbons.png",
            Style::Mac => "iliada/dunes.png",
        }
    }
}

fn rgb(hex: u32) -> Srgb {
    let c = |shift: u32| ((hex >> shift) & 0xff) as f32 / 255.0;
    Srgb::new(c(16), c(8), c(0))
}

fn rgba(hex: u32) -> Srgba {
    let c = rgb(hex);
    Srgba::new(c.red, c.green, c.blue, 1.0)
}

pub(crate) type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// A RON list of strings: `["a", "b"]`.
fn ron_list(items: &[&str]) -> String {
    format!("[{}]", items.iter().map(|s| format!("{s:?}")).collect::<Vec<_>>().join(", "))
}

/// Iliada's own icons, after the Greeks (nix/modules/branding.nix), and
/// COSMIC's theme, which has the plain ones.
const GREEK_ICONS: &str = "Iliada";
const PLAIN_ICONS: &str = "Cosmic";
/// The plain ones for dark mode: black tiles where the others are white.
const DARK_ICONS: &str = "IliadaDark";

/// Is this icon theme one of Iliada's? Another one someone chose stays.
fn ours(theme: Option<&str>) -> bool {
    theme.is_none_or(|t| [GREEK_ICONS, PLAIN_ICONS, DARK_ICONS].contains(&t) || icons::ONE.contains(&t))
}

fn is_dark(root: &Path) -> bool {
    read_key(root, THEME_MODE_ID, "is_dark").is_none_or(|v| v.trim() != "false")
}

/// The icons `style` brings: its own for Iliada's style, for the others the
/// ones the person chose (see [`icons`]), which can depend on dark mode.
fn write_icons(style: Style, root: &Path, places: &icons::Places) -> Result<()> {
    let now = icon_theme(root);
    let choice = icons::choice(root);
    let theme = match (style, choice.look) {
        (Style::Iliada, _) => GREEK_ICONS,
        _ if !ours(now.as_deref()) => return Ok(()),
        (_, icons::Look::Colour) if !is_dark(root) => PLAIN_ICONS,
        (_, icons::Look::Colour | icons::Look::Dark) => DARK_ICONS,
        (_, icons::Look::One) => places.make(&choice, icon_colour(root, choice.colour), now.as_deref())?,
    };
    if now.as_deref() != Some(theme) {
        write_key(root, "com.system76.CosmicTk", 1, "icon_theme", &format!("{theme:?}"))?;
    }
    Ok(())
}

fn icon_theme(root: &Path) -> Option<String> {
    read_key(root, "com.system76.CosmicTk", "icon_theme").map(|t| t.trim_matches('"').to_owned())
}

/// The colour for one-colour icons, by its name in [`icons::COLOURS`]. Their
/// tiles are black, so it is the one for dark mode.
pub fn icon_colour(root: &Path, name: &str) -> crate::tint::Colour {
    let own = Style::Mac.dark();
    let colour = match name {
        "graphite" => return [0.62, 0.65, 0.70],
        "accent" => accent_now(root),
        name => with_accent(own.clone(), name, None).and_then(|b| b.accent),
    };
    let colour = colour.or(own.accent).unwrap_or_else(|| rgb(0x0A84FF));
    [colour.red, colour.green, colour.blue]
}

/// The accent colour on this person's desktop in dark mode.
fn accent_now(root: &Path) -> Option<Srgb> {
    let theme = root.join(DARK_THEME_ID).join(format!("v{}", Theme::VERSION));
    if !theme.join("accent").exists() {
        return current(root).unwrap_or(Style::DEFAULT).dark().accent;
    }
    let config = Config::with_custom_path(DARK_THEME_ID, Theme::VERSION, root.parent()?.to_owned()).ok()?;
    let c = Theme::get_entry(&config).unwrap_or_else(|(_, theme)| theme).accent.base;
    Some(Srgb::new(c.red, c.green, c.blue))
}

/// The icons as they should be now, whoever changed dark mode, the accent
/// colour or the apps: Settings, Homer, Search or the sunset (the
/// iliada-icons service). Iliada's style has one set for all, and an icon
/// theme picked over it stays.
pub fn refresh_icons(root: &Path) -> Result<()> {
    match current(root).unwrap_or(Style::DEFAULT) {
        Style::Iliada => Ok(()),
        style => write_icons(style, root, &icons::Places::of_this_person()),
    }
}

/// Remember how icons should look, and show it.
pub fn choose_icons(root: &Path, choice: &icons::Choice) -> Result<()> {
    choose_icons_in(root, choice, &icons::Places::of_this_person())
}

fn choose_icons_in(root: &Path, choice: &icons::Choice, places: &icons::Places) -> Result<()> {
    let style = current(root).unwrap_or(Style::DEFAULT);
    if style == Style::Iliada {
        return Err("the Iliada style has icons of its own; choose another style first".into());
    }
    icons::save(root, choice)?;
    // They ask for Iliada's icons, so another theme does not stay.
    if !ours(icon_theme(root).as_deref()) {
        write_key(root, "com.system76.CosmicTk", 1, "icon_theme", &format!("{DARK_ICONS:?}"))?;
    }
    write_icons(style, root, places)
}

/// The files a layout consists of: (config id, version, key, RON value).
fn layout_files(l: &Layout) -> Vec<(&'static str, u64, &'static str, String)> {
    vec![
        ("com.system76.CosmicPanel", 1, "entries", ron_list(&l.entries)),
        ("com.system76.CosmicPanel.Panel", 1, "anchor", l.bar_anchor.to_owned()),
        ("com.system76.CosmicPanel.Panel", 1, "size", l.bar_size.to_owned()),
        (
            "com.system76.CosmicPanel.Panel",
            1,
            "plugins_wings",
            format!("Some(({}, {}))", ron_list(&l.bar_start), ron_list(&l.bar_end)),
        ),
        ("com.system76.CosmicPanel.Panel", 1, "plugins_center", format!("Some({})", ron_list(&l.bar_center))),
        ("com.system76.CosmicPanel.Dock", 1, "plugins_center", format!("Some({})", ron_list(&l.dock))),
        ("com.system76.CosmicTk", 1, "mac_window_buttons", l.mac_window_buttons.to_string()),
    ]
}

fn write_key(root: &Path, id: &str, version: u64, key: &str, value: &str) -> Result<()> {
    Ok(iliada_types::cosmic::write_key(root, id, version, key, value)?)
}

/// `theme` with words in the accent color that keep the color. Where the
/// color itself is too light to read, COSMIC gives up and makes them black
/// (in a dark theme white): links and the page that is open did not look
/// chosen. This is the nearest shade that can be read.
pub fn readable(mut theme: Theme) -> Theme {
    let gave_up = |c: Srgba| c.red == c.green && c.green == c.blue && (c.red == 0.0 || c.red == 1.0);
    if !theme.accent_text.is_some_and(gave_up) {
        return theme;
    }
    let (accent, end) = (theme.accent.base, if theme.is_dark { 1.0 } else { 0.0 });
    let behind = [theme.bg_color(), theme.primary_container_color()];
    let shade = (0..=100).map(|n| {
        let mix = |c: f32| c + (end - c) * n as f32 / 100.0;
        Srgba::new(mix(accent.red), mix(accent.green), mix(accent.blue), 1.0)
    });
    let reads = |c: &Srgba| behind.iter().all(|b| b.color.relative_contrast(c.color) >= 4.5);
    if let Some(color) = shade.into_iter().find(reads) {
        theme.accent_text = Some(color);
        theme.link_button.on = color;
        theme.text_button.on = color;
    }
    theme
}

/// Write these themes under `<root>/cosmic`. The theme on the screen
/// comes first, so the change shows at once; the other mode's follows. They
/// are made in a folder of their own, and only the keys that differ are
/// moved over: writing all of them (some 200 files) made the bar, the dock
/// and every app draw themselves again and again.
fn write_themes(dark: ThemeBuilder, light: ThemeBuilder, root: &Path) -> Result<()> {
    let cosmic = root.join("cosmic");
    let made = root.join(format!(".iliada-style-{}", std::process::id()));
    let dark = (dark, DARK_THEME_BUILDER_ID, DARK_THEME_ID);
    let light = (light, LIGHT_THEME_BUILDER_ID, LIGHT_THEME_ID);
    let dark_now = is_dark(&cosmic);
    let written = (|| {
        for (builder, builder_id, theme_id) in if dark_now { [dark, light] } else { [light, dark] } {
            readable(builder.clone().build()).write_entry(&Config::with_custom_path(
                theme_id,
                Theme::VERSION,
                made.clone(),
            )?)?;
            move_changed(&made.join("cosmic"), &cosmic, theme_id, Theme::VERSION)?;
            builder.write_entry(&Config::with_custom_path(builder_id, ThemeBuilder::VERSION, made.clone())?)?;
            move_changed(&made.join("cosmic"), &cosmic, builder_id, ThemeBuilder::VERSION)?;
            write_older_theme(&cosmic, theme_id)?;
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&made);
    written
}

/// Write each key of `id` in `from` that is not the same in `to`.
fn move_changed(from: &Path, to: &Path, id: &str, version: u64) -> Result<()> {
    for entry in std::fs::read_dir(from.join(id).join(format!("v{version}")))? {
        let path = entry?.path();
        let Some(key) = path.file_name().and_then(|n| n.to_str()) else { continue };
        if !key.starts_with('.') && path.is_file() {
            write_key(to, id, version, key, &std::fs::read_to_string(&path)?)?;
        }
    }
    Ok(())
}

/// Apps built on an older libcosmic (Document Reader) read the theme's
/// version 1, with colours written as numbers rather than "#RRGGBBAA".
/// Without it they drew in COSMIC's own colours (a cyan accent). The
/// desktop's sign-in service (iliada-look) does the same.
fn write_older_theme(root: &Path, id: &str) -> Result<()> {
    for entry in std::fs::read_dir(root.join(id).join(format!("v{}", Theme::VERSION)))? {
        let path = entry?.path();
        let Some(key) = path.file_name().and_then(|n| n.to_str()) else { continue };
        if key.starts_with('.') || !path.is_file() {
            continue;
        }
        write_key(root, id, 1, key, &older_colours(&std::fs::read_to_string(&path)?))?;
    }
    Ok(())
}

/// `"#D6A257FF"` becomes `(red: 0.8392157, green: 0.63529414, blue: 0.34117648, alpha: 1.0)`.
fn older_colours(ron: &str) -> String {
    let mut out = String::with_capacity(ron.len() * 2);
    let mut rest = ron;
    while let Some(i) = rest.find("\"#") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        let digits = after.bytes().take_while(u8::is_ascii_hexdigit).count();
        if (digits == 6 || digits == 8) && after.as_bytes().get(digits) == Some(&b'"') {
            let part = |k: usize| f32::from(u8::from_str_radix(&after[k..k + 2], 16).unwrap_or(0)) / 255.0;
            let alpha = if digits == 8 { part(6) } else { 1.0 };
            out.push_str(&format!(
                "(red: {:?}, green: {:?}, blue: {:?}, alpha: {:?})",
                part(0),
                part(2),
                part(4),
                alpha
            ));
            rest = &after[digits + 1..];
        } else {
            out.push_str("\"#");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Dark mode, and it does not follow sunrise and sunset.
pub fn default_mode() -> ThemeMode {
    ThemeMode { is_dark: true, auto_switch: false }
}

/// Iliada's system defaults (built into the system): the default style,
/// dark mode, and the default wallpaper, under `<dir>/cosmic`.
/// `wallpapers` is where the wallpapers are at build time.
pub fn write_defaults(dir: &Path, wallpapers: &Path) -> Result<()> {
    let root = dir.join("cosmic");
    write_themes(Style::DEFAULT.dark(), Style::DEFAULT.light(), dir)?;
    default_mode().write_entry(&Config::with_custom_path(THEME_MODE_ID, ThemeMode::VERSION, dir.to_owned())?)?;
    for (id, version, key, value) in layout_files(&Style::DEFAULT.layout()) {
        write_key(&root, id, version, key, &value)?;
    }
    write_icons(Style::DEFAULT, &root, &icons::Places::of_this_person())?;
    let wallpaper = iliada_types::cosmic::wallpaper_entry(&wallpapers.join(Style::DEFAULT.wallpaper()));
    write_key(&root, "com.system76.CosmicBackground", 1, "all", &wallpaper)?;
    // The volume ends at 100: the bar, the keys and Settings, Sound, where a
    // switch allows more.
    write_key(&root, "com.system76.CosmicAudio", 1, "amplification_sink", "false")?;
    // Off until Settings turns Mac shortcuts on. Written so the compositor
    // finds the key instead of logging that it is missing.
    write_key(&root, "com.system76.CosmicComp", 1, "mac_shortcuts", "false")?;
    // Workspaces loads the whole compositor config at once. A missing key
    // makes that load fail, even though the compositor itself uses defaults.
    for (key, value) in COMP_DEFAULTS {
        write_key(&root, "com.system76.CosmicComp", 1, key, value)?;
    }
    Ok(())
}

/// Light or dark, chosen by the person: it stays so at sunrise and sunset.
pub fn set_dark(root: &Path, dark: bool) -> Result<()> {
    Ok(iliada_types::cosmic::set_dark(root, dark)?)
}

/// COSMIC's compositor defaults, as cosmic-config writes them. Workspaces
/// still reads `cursor_hide_timeout`; the compositor reads `cursor_hide`.
/// Both are written so each program finds what it asks for.
const COMP_DEFAULTS: &[(&str, &str)] = &[
    (
        "workspaces",
        "(workspace_mode:OutputBound,workspace_layout:Vertical,action_on_typing:None,workspace_wraparound:true)",
    ),
    ("pinned_workspaces", "[]"),
    ("input_default", "(state:Enabled)"),
    ("input_touchpad_override", "None"),
    ("input_devices", "{}"),
    ("keyboard_config", "(numlock_state:BootOff)"),
    ("autotile", "false"),
    ("autotile_behavior", "Global"),
    ("active_hint", "true"),
    ("focus_follows_cursor", "false"),
    ("cursor_follows_focus", "false"),
    ("focus_follows_cursor_delay", "250"),
    ("descale_xwayland", "fractional"),
    ("xwayland_eavesdropping", "(keyboard:None,pointer:false)"),
    ("edge_snap_threshold", "0"),
    (
        "accessibility_zoom",
        "(start_on_login:false,show_overlay:true,increment:50,view_moves:Continuously,enable_mouse_zoom_shortcuts:true)",
    ),
    ("appearance_settings", "(clip_floating_windows:true,clip_tiled_windows:true,shadow_tiled_windows:false)"),
    ("cursor_hide_timeout", "None"),
    ("cursor_hide", "(idle_timeout:None,fullscreen_idle_timeout:Some(3),while_typing:false,after_touch:true)"),
    ("cursor_shake_to_find", "true"),
    ("activation_policy", "Focus"),
    // Qt apps (VLC, OBS Studio) leave it to the desktop: otherwise they draw
    // buttons of their own kind, on the right in every style.
    ("decoration_preference", "ServerSide"),
    ("mac_gestures", "false"),
];

/// This person's COSMIC settings folder (`~/.config/cosmic`).
pub fn user_config_root() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"))
        .join("cosmic")
}

/// The style this person chose, if any (written by [`apply`]).
pub fn current(root: &Path) -> Option<Style> {
    let raw = std::fs::read_to_string(root.join("org.iliada.Style/v1/style")).ok()?;
    Style::from_id(raw.trim().trim_matches('"'))
}

/// Whether this person's wallpaper is one of Iliada's style wallpapers (or
/// the system default): only then does picking a style change it.
pub fn wallpaper_is_from_a_style(root: &Path) -> bool {
    let Ok(entry) = std::fs::read_to_string(root.join("com.system76.CosmicBackground/v1/all")) else {
        return true; // still the system default
    };
    let ours = Style::ALL.iter().map(|s| s.wallpaper()).chain(["iliada/wine-dark-sea.png"]);
    ours.into_iter().any(|w| entry.contains(w)) || entry.contains("/nix/store/")
}

/// The Mac behaviours the Mac-like style suggests, each its own setting
/// elsewhere in Settings: (config id, key). On is `true` for each.
const MAC_BEHAVIOURS: [(&str, &str); 3] = [
    // Desktop, Window management: the green button opens full screen.
    ("com.system76.CosmicTk", "maximize_full_screen"),
    // Keyboard, Keyboard shortcuts: Mac shortcuts.
    ("com.system76.CosmicComp", "mac_shortcuts"),
    // Touchpad: Mac-style gestures.
    ("com.system76.CosmicComp", "mac_gestures"),
];

/// Whether this person wants the Mac-like style's behaviours with it (the
/// "Also use Mac behaviour" tick). Until they say, on for someone who picked
/// a style, and off for someone who never did: the default style is the look
/// only, so no key does something new on a computer that was only updated.
pub fn mac_behaviour_wanted(root: &Path) -> bool {
    match read_key(root, "org.iliada.Style", "mac_behaviour") {
        Some(v) => v != "false",
        None => current(root).is_some(),
    }
}

/// The "Also use Mac behaviour" tick: remembered, and applied at once when
/// the Mac-like style is the one in use.
pub fn choose_mac_behaviour(root: &Path, on: bool) -> Result<()> {
    write_key(root, "org.iliada.Style", 1, "mac_behaviour", &on.to_string())?;
    if current(root).unwrap_or(Style::DEFAULT) == Style::Mac {
        set_mac_behaviour(root, on)?;
    }
    Ok(())
}

fn read_key(root: &Path, id: &str, key: &str) -> Option<String> {
    std::fs::read_to_string(root.join(id).join("v1").join(key)).ok().map(|v| v.trim().to_owned())
}

/// Turn the Mac behaviours on or off. A behaviour the person set
/// themselves stays: each changes only while it still holds what Iliada
/// last wrote (or its default, off, if Iliada never wrote it).
pub fn set_mac_behaviour(root: &Path, on: bool) -> Result<()> {
    let want = on.to_string();
    for (id, key) in MAC_BEHAVIOURS {
        let now = read_key(root, id, key).unwrap_or_else(|| "false".into());
        let ours = read_key(root, "org.iliada.Style", key).unwrap_or_else(|| "false".into());
        if now == ours && now != want {
            write_key(root, id, 1, key, &want)?;
        }
        if now == ours || now == want {
            write_key(root, "org.iliada.Style", 1, key, &want)?;
        }
    }
    if on {
        workspaces_side_by_side(root)?;
    }
    Ok(())
}

/// Workspaces side by side, as a Mac's: swiping sideways and Ctrl+Left or
/// Right move between them (COSMIC uses Left and Right only then).
fn workspaces_side_by_side(root: &Path) -> Result<()> {
    let now = read_key(root, "com.system76.CosmicComp", "workspaces");
    write_key(root, "com.system76.CosmicComp", 1, "workspaces", &side_by_side(now.as_deref()))
}

/// The workspaces setting `now` with the workspaces side by side, however
/// it is spaced: Settings writes `workspace_layout: Vertical` over several
/// lines, the system's defaults `workspace_layout:Vertical` on one.
fn side_by_side(now: Option<&str>) -> String {
    const KEY: &str = "workspace_layout";
    let fresh = || "(\n    workspace_mode: OutputBound,\n    workspace_layout: Horizontal,\n)".to_owned();
    let Some(now) = now.filter(|v| v.starts_with('(')) else { return fresh() };
    let Some(at) = now.find(KEY) else {
        return now.replacen('(', "(\n    workspace_layout: Horizontal,", 1);
    };
    let after = &now[at + KEY.len()..];
    let Some(colon) = after.find(':') else { return fresh() };
    let value = &after[colon + 1..];
    let start = value.len() - value.trim_start().len();
    let end = value[start..].find(|c: char| !c.is_alphanumeric()).map_or(value.len(), |i| start + i);
    format!("{}{KEY}{}{}Horizontal{}", &now[..at], &after[..=colon], &value[..start], &value[end..])
}

pub const ACCENTS: [&str; 9] = ["blue", "indigo", "purple", "pink", "red", "orange", "yellow", "green", "grey"];

/// `b` with one of the accent colours Settings offers. The outline of the
/// window in use follows it where it had the old one.
fn with_accent(mut b: ThemeBuilder, colour: &str, own: Option<Srgb>) -> Option<ThemeBuilder> {
    let p = b.palette.as_ref();
    let accent = match colour {
        // COSMIC's own "blue" is a turquoise.
        "blue" => rgba(if p.name.contains("light") { 0x007AFF } else { 0x0A84FF }),
        "indigo" => p.accent_indigo,
        "purple" => p.accent_purple,
        "pink" => p.accent_pink,
        "red" => p.accent_red,
        "orange" => p.accent_orange,
        "yellow" => p.accent_yellow,
        "green" => p.accent_green,
        "grey" => p.accent_warm_grey,
        "default" => return Some(outlined(b, own)),
        _ => return None,
    };
    let accent = Srgb::new(accent.red, accent.green, accent.blue);
    b = outlined(b, Some(accent));
    Some(b)
}

fn outlined(mut b: ThemeBuilder, accent: Option<Srgb>) -> ThemeBuilder {
    if b.window_hint.is_some() && b.window_hint == b.accent {
        b.window_hint = accent;
    }
    b.accent = accent;
    b
}

/// Another accent colour for this person, dark and light; `default`: the
/// style's own.
pub fn apply_accent(colour: &str, root: &Path) -> Result<()> {
    let style = current(root).unwrap_or(Style::DEFAULT);
    let now = |config: std::result::Result<Config, cosmic::cosmic_config::Error>| -> Result<ThemeBuilder> {
        Ok(ThemeBuilder::get_entry(&config?).unwrap_or_else(|(_, b)| b))
    };
    let unknown = || format!("the accent colours are {} and default", ACCENTS.join(", "));
    let dark = with_accent(now(ThemeBuilder::dark_config())?, colour, style.dark().accent).ok_or_else(unknown)?;
    let light = with_accent(now(ThemeBuilder::light_config())?, colour, style.light().accent).ok_or_else(unknown)?;
    write_themes(dark, light, root.parent().unwrap_or(root))?;
    // One-colour icons can have the accent colour.
    refresh_icons(root)
}

/// Apply `style` to this person's desktop (under `root`, normally
/// [`user_config_root`]): theme, glass, layout, and the wallpaper when
/// `wallpaper` is true. Light or dark stays as the person has it. The
/// Mac-like style also turns on the Mac behaviours when `mac_behaviour`;
/// another style turns off those it turned on.
pub fn apply(style: Style, root: &Path, wallpaper: bool, mac_behaviour: bool) -> Result<()> {
    let config_dir = root.parent().unwrap_or(root).to_owned();
    write_themes(style.dark(), style.light(), &config_dir)?;
    // The taskbar and the bar on top are one to COSMIC. A hidden taskbar is
    // not a wish for a hidden bar.
    let bar = "com.system76.CosmicPanel.Panel";
    let moves = read_key(root, bar, "anchor").is_some_and(|now| now != style.layout().bar_anchor);
    if moves && read_key(root, bar, "autohide").is_some() {
        write_key(root, bar, 1, "autohide", "Never")?;
        write_key(root, bar, 1, "exclusive_zone", "true")?;
    }
    for (id, version, key, value) in layout_files(&style.layout()) {
        write_key(root, id, version, key, &value)?;
    }
    write_icons(style, root, &icons::Places::of_this_person())?;
    set_mac_behaviour(root, style == Style::Mac && mac_behaviour)?;
    if wallpaper {
        let entry = iliada_types::cosmic::wallpaper_entry(&Path::new(WALLPAPERS).join(style.wallpaper()));
        write_key(root, "com.system76.CosmicBackground", 1, "all", &entry)?;
    }
    write_key(root, "org.iliada.Style", 1, "style", &format!("{:?}", style.id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("iliada-style-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn iliada_is_bronze_on_neutral_grey() {
        let t = Style::Iliada.dark().build();
        let a = t.accent_color();
        assert!(a.red > a.green && a.green > a.blue, "bronze: red > green > blue, got {a:?}");
        let bg = t.bg_color();
        assert!((bg.blue - bg.red).abs() < 0.03, "a neutral background, got {bg:?}");
        assert!(!Style::Iliada.light().build().is_dark);
        assert!(default_mode().is_dark && !default_mode().auto_switch);
    }

    #[test]
    fn another_accent_colour_keeps_the_rest_of_the_style() {
        for b in [Style::Iliada.dark(), Style::Mac.light()] {
            for colour in ACCENTS {
                let new = with_accent(b.clone(), colour, b.accent).unwrap();
                // The Mac-like style's own is the blue one.
                if b.accent != Some(rgb(0x007AFF)) || colour != "blue" {
                    assert_ne!(new.accent, b.accent, "{colour}");
                }
                assert_eq!(new.bg_color, b.bg_color);
                let followed = b.window_hint == b.accent;
                assert_eq!(new.window_hint == new.accent, followed, "a grey outline stays grey");
                assert_eq!(with_accent(new, "default", b.accent).unwrap().accent, b.accent);
            }
        }
        assert!(with_accent(Style::Mac.dark(), "sparkly", None).is_none());
    }

    /// It was COSMIC's, a turquoise.
    #[test]
    fn blue_is_blue() {
        for b in [Style::Mac.dark(), Style::Mac.light(), Style::Iliada.dark(), Style::Cosmic.light()] {
            let blue = with_accent(b, "blue", None).unwrap().accent.unwrap();
            assert!(blue.blue > 0.9 && blue.green < 0.6 && blue.red < 0.1, "{blue:?}");
        }
    }

    #[test]
    fn a_hidden_taskbar_does_not_hide_the_bar_on_top() {
        let root = temp("taskbar").join("cosmic");
        let bar = "com.system76.CosmicPanel.Panel";
        let hides = || read_key(&root, bar, "autohide");
        apply(Style::Classic, &root, false, false).unwrap();
        write_key(&root, bar, 1, "autohide", "OnOverlap").unwrap();
        apply(Style::Classic, &root, false, false).unwrap();
        assert_eq!(hides().as_deref(), Some("OnOverlap"), "the same bar");
        apply(Style::Mac, &root, false, false).unwrap();
        assert_eq!(hides().as_deref(), Some("Never"));
        let _ = std::fs::remove_dir_all(root.parent().unwrap());
    }

    #[test]
    fn words_in_the_accent_color_keep_the_color() {
        let black = Srgba::new(0.0, 0.0, 0.0, 1.0);
        assert_eq!(Style::Mac.light().build().accent_text, Some(black), "COSMIC does it itself now");
        for s in Style::ALL {
            for t in [readable(s.light().build()), readable(s.dark().build())] {
                let c = t.accent_text_color();
                assert!(t.bg_color().color.relative_contrast(c.color) >= 4.0, "{s:?} cannot be read: {c:?}");
                assert!(c.red != c.green || c.green != c.blue, "{s:?} lost its color: {c:?}");
            }
        }
        let blue = readable(Style::Mac.light().build());
        assert!(blue.accent_text_color().blue > 0.6 && blue.accent_text_color().red < 0.1);
        assert_eq!(blue.link_button.on, blue.accent_text_color());
        // One that COSMIC made well stays.
        let dark = Style::Mac.dark().build();
        assert_eq!(readable(dark.clone()).accent_text, dark.accent_text);
    }

    #[test]
    fn styles_have_ids_cosmic_is_stock_and_glass_is_per_style() {
        for s in Style::ALL {
            assert_eq!(Style::from_id(s.id()), Some(s));
        }
        assert_eq!(Style::Cosmic.dark().build().accent_color(), ThemeBuilder::dark().build().accent_color());
        assert!(Style::Mac.light().build().accent_color().blue > 0.9);
        assert!(!Style::Iliada.dark().frosted_panel && !Style::Iliada.dark().frosted_windows);
        assert!(!Style::Classic.light().frosted_panel);
        assert!(Style::Mac.light().frosted_applets && Style::Mac.dark().frosted_panel);
        assert!(Style::ALL.iter().all(|s| *s == Style::Cosmic || !s.dark().frosted_windows));
    }

    #[test]
    fn the_default_is_mac_like_with_a_thin_grey_window_edge() {
        assert_eq!(Style::DEFAULT, Style::Mac);
        assert_eq!(Style::ALL[0], Style::DEFAULT);
        for b in [Style::Mac.dark(), Style::Mac.light()] {
            let edge = b.window_hint.unwrap();
            assert!(edge.red == edge.green && edge.green == edge.blue, "a grey, got {edge:?}");
            assert_eq!(b.active_hint, 1);
        }
        assert_eq!(Style::Iliada.dark().window_hint, Style::Iliada.dark().accent);
    }

    #[test]
    fn someone_who_never_picked_a_style_keeps_their_keys() {
        let config = temp("never-picked");
        let root = config.join("cosmic");
        assert!(!mac_behaviour_wanted(&root), "the default style is the look only");
        // The tick works on the default style too, before any style is picked.
        choose_mac_behaviour(&root, true).unwrap();
        assert!(mac_behaviour_wanted(&root));
        assert_eq!(read_key(&root, "com.system76.CosmicComp", "mac_shortcuts").as_deref(), Some("true"));
        choose_mac_behaviour(&root, false).unwrap();
        assert_eq!(read_key(&root, "com.system76.CosmicComp", "mac_shortcuts").as_deref(), Some("false"));
        std::fs::remove_dir_all(&config).unwrap();

        // Someone who picked another style is offered them with the Mac-like one.
        apply(Style::Classic, &root, false, false).unwrap();
        assert!(mac_behaviour_wanted(&root));
        std::fs::remove_dir_all(&config).unwrap();
    }

    #[test]
    fn classic_is_one_taskbar_at_the_bottom() {
        let l = Style::Classic.layout();
        assert_eq!(l.entries, ["Panel"]);
        assert_eq!(l.bar_anchor, "Bottom");
        assert!(l.bar_center.contains(&"com.system76.CosmicAppList"));
        assert!(l.bar_end.contains(&"org.iliada.NotificationCenterApplet"));
        assert_eq!(Style::Mac.layout().entries, ["Panel", "Dock"]);
    }

    #[test]
    fn layout_files_are_cosmic_ron() {
        let files = layout_files(&Style::Classic.layout());
        let get = |key: &str| files.iter().find(|f| f.2 == key).unwrap().3.clone();
        assert_eq!(get("entries"), r#"["Panel"]"#);
        assert!(get("plugins_wings").starts_with("Some(([], [\"com.system76.CosmicAppletInputSources\""));
        assert!(get("plugins_center").starts_with("Some([\"com.system76.CosmicPanelAppButton\""));
        assert!(!get("plugins_wings").contains("CosmicAppletTiling"));
    }

    #[test]
    fn older_apps_get_colours_as_numbers() {
        assert_eq!(
            older_colours("(base: \"#FF0000FF\", name: \"#dark\", on: \"#00FF00\")"),
            "(base: (red: 1.0, green: 0.0, blue: 0.0, alpha: 1.0), name: \"#dark\", on: (red: 0.0, green: 1.0, blue: 0.0, alpha: 1.0))"
        );
    }

    #[test]
    fn apply_writes_theme_layout_wallpaper_and_choice() {
        let config = temp("apply");
        let root = config.join("cosmic");
        apply(Style::Classic, &root, true, true).unwrap();
        let accent = std::fs::read_to_string(root.join("com.system76.CosmicTheme.Dark/v2/accent")).unwrap();
        assert!(accent.contains("#4CA0E0"), "{accent}");
        let older = std::fs::read_to_string(root.join("com.system76.CosmicTheme.Dark/v1/accent")).unwrap();
        assert!(older.contains("(red: ") && !older.contains('#'), "{older}");
        assert_eq!(std::fs::read_to_string(root.join("com.system76.CosmicPanel.Panel/v1/anchor")).unwrap(), "Bottom");
        let bg = std::fs::read_to_string(root.join("com.system76.CosmicBackground/v1/all")).unwrap();
        assert!(bg.contains("iliada/ribbons.png"), "{bg}");
        assert_eq!(current(&root), Some(Style::Classic));
        // A setting never written is off.
        let tk = |key: &str| read_key(&root, "com.system76.CosmicTk", key).unwrap_or_else(|| "false".into());
        assert_eq!((tk("mac_window_buttons").as_str(), tk("maximize_full_screen").as_str()), ("false", "false"));
        apply(Style::Mac, &root, false, true).unwrap();
        assert_eq!((tk("mac_window_buttons").as_str(), tk("maximize_full_screen").as_str()), ("true", "true"));
        assert!(wallpaper_is_from_a_style(&root));
        std::fs::remove_dir_all(&config).unwrap();
    }

    #[test]
    fn iliadas_style_has_its_own_icons() {
        let config = temp("icons");
        let root = config.join("cosmic");
        let icons = || read_key(&root, "com.system76.CosmicTk", "icon_theme");
        apply(Style::Mac, &root, false, true).unwrap();
        assert_eq!(icons().as_deref(), Some("\"IliadaDark\""), "dark is the default");
        apply(Style::Iliada, &root, false, true).unwrap();
        assert_eq!(icons().as_deref(), Some("\"Iliada\""));
        apply(Style::Classic, &root, false, true).unwrap();
        assert_eq!(icons().as_deref(), Some("\"IliadaDark\""));
        // A theme of one's own stays when a style without icons is picked.
        write_key(&root, "com.system76.CosmicTk", 1, "icon_theme", "\"Papirus\"").unwrap();
        apply(Style::Mac, &root, false, true).unwrap();
        assert_eq!(icons().as_deref(), Some("\"Papirus\""));
        std::fs::remove_dir_all(&config).unwrap();
    }

    #[test]
    fn icons_follow_dark_and_light() {
        let config = temp("icons-mode");
        let root = config.join("cosmic");
        let icons = || read_key(&root, "com.system76.CosmicTk", "icon_theme");
        // Someone who never picked a style has the default one.
        for (dark, theme) in [(false, "\"Cosmic\""), (true, "\"IliadaDark\""), (false, "\"Cosmic\"")] {
            set_dark(&root, dark).unwrap();
            refresh_icons(&root).unwrap();
            assert_eq!(icons().as_deref(), Some(theme));
        }
        // The Greek icons are for both, and a theme of one's own stays.
        for (style, theme) in [(Style::Iliada, "\"Iliada\""), (Style::Mac, "\"Papirus\"")] {
            apply(style, &root, false, true).unwrap();
            write_key(&root, "com.system76.CosmicTk", 1, "icon_theme", theme).unwrap();
            set_dark(&root, true).unwrap();
            refresh_icons(&root).unwrap();
            assert_eq!(icons().as_deref(), Some(theme));
        }
        std::fs::remove_dir_all(&config).unwrap();
    }

    #[test]
    fn icons_look_as_chosen() {
        let config = temp("icons-chosen");
        let root = config.join("cosmic");
        let places = icons::Places {
            iliada: concat!(env!("CARGO_MANIFEST_DIR"), "/../../nix/branding/dark-icons").into(),
            apps: config.join("none"),
            own: config.join("icons"),
        };
        let now = || icon_theme(&root).unwrap();
        let mut choice = icons::Choice::default();
        let mut say = |word: &str| {
            assert!(choice.say(word));
            choose_icons_in(&root, &choice, &places).unwrap();
            now()
        };
        set_dark(&root, false).unwrap();
        assert_eq!(say("dark"), DARK_ICONS, "in light mode too");
        // An icon theme from elsewhere gives way when they choose.
        write_key(&root, "com.system76.CosmicTk", 1, "icon_theme", "\"Papirus\"").unwrap();
        assert_eq!(say("colour"), PLAIN_ICONS);
        let orange = say("orange");
        assert!(icons::ONE.contains(&orange.as_str()));
        let blue = say("blue");
        assert!(icons::ONE.contains(&blue.as_str()) && blue != orange);
        // Dark mode changes nothing about them.
        set_dark(&root, true).unwrap();
        write_icons(Style::Mac, &root, &places).unwrap();
        assert_eq!(now(), blue);
        // Iliada's style has its own icons.
        apply(Style::Iliada, &root, false, true).unwrap();
        assert_eq!(now(), GREEK_ICONS);
        assert!(choose_icons_in(&root, &icons::Choice::default(), &places).is_err());
        std::fs::remove_dir_all(&config).unwrap();
    }

    #[test]
    fn one_colour_icons_have_the_accent_colour() {
        let config = temp("icons-accent");
        let root = config.join("cosmic");
        let own = Style::DEFAULT.dark().accent.unwrap();
        assert_eq!(icon_colour(&root, "accent"), [own.red, own.green, own.blue]);
        let green = with_accent(Style::Mac.dark(), "green", None).unwrap();
        write_themes(green.clone(), Style::Mac.light(), &config).unwrap();
        let (is, want) = (icon_colour(&root, "accent"), green.accent.unwrap());
        assert!((is[0] - want.red).abs() + (is[1] - want.green).abs() + (is[2] - want.blue).abs() < 0.02, "{is:?}");
        let all: Vec<_> = icons::COLOURS[1..].iter().map(|c| icon_colour(&root, c)).collect();
        assert!((1..all.len()).all(|i| !all[..i].contains(&all[i])), "each is another colour");
        std::fs::remove_dir_all(&config).unwrap();
    }

    #[test]
    fn mac_behaviour_follows_the_style_but_a_choice_of_ones_own_stays() {
        let config = temp("behaviour");
        let root = config.join("cosmic");
        let comp = |key: &str| read_key(&root, "com.system76.CosmicComp", key);
        let tk = |key: &str| read_key(&root, "com.system76.CosmicTk", key);

        // The Mac-like style turns them on, with workspaces side by side.
        apply(Style::Mac, &root, false, true).unwrap();
        assert_eq!(comp("mac_shortcuts").as_deref(), Some("true"));
        assert_eq!(comp("mac_gestures").as_deref(), Some("true"));
        assert_eq!(tk("maximize_full_screen").as_deref(), Some("true"));
        assert!(comp("workspaces").unwrap().contains("workspace_layout: Horizontal"));

        // The person turns gestures off themselves; another style turns the
        // rest off, and gestures stay as they set them.
        write_key(&root, "com.system76.CosmicComp", 1, "mac_gestures", "false").unwrap();
        apply(Style::Iliada, &root, false, true).unwrap();
        assert_eq!(comp("mac_shortcuts").as_deref(), Some("false"));
        assert_eq!(tk("maximize_full_screen").as_deref(), Some("false"));

        // They turn Mac shortcuts on themselves under Iliada's style: the
        // Mac-like style without its behaviours leaves them on.
        write_key(&root, "com.system76.CosmicComp", 1, "mac_shortcuts", "true").unwrap();
        apply(Style::Mac, &root, false, false).unwrap();
        apply(Style::Classic, &root, false, true).unwrap();
        assert_eq!(comp("mac_shortcuts").as_deref(), Some("true"));
        assert_eq!(tk("maximize_full_screen").as_deref(), Some("false"));
        std::fs::remove_dir_all(&config).unwrap();
    }

    #[test]
    fn workspaces_keep_their_other_settings() {
        let config = temp("workspaces");
        let root = config.join("cosmic");
        write_key(
            &root,
            "com.system76.CosmicComp",
            1,
            "workspaces",
            "(\n    workspace_mode: Global,\n    workspace_layout: Vertical,\n)",
        )
        .unwrap();
        workspaces_side_by_side(&root).unwrap();
        let w = read_key(&root, "com.system76.CosmicComp", "workspaces").unwrap();
        assert!(w.contains("workspace_mode: Global") && w.contains("workspace_layout: Horizontal"), "{w}");
        std::fs::remove_dir_all(&config).unwrap();
    }

    /// Ctrl+Right did nothing on a computer whose setting was written on one
    /// line: the compositor uses Left and Right only side by side.
    #[test]
    fn workspaces_go_side_by_side_however_the_setting_is_written() {
        let (_, default) = COMP_DEFAULTS.iter().find(|(k, _)| *k == "workspaces").unwrap();
        for now in [
            *default,
            "(workspace_mode:Global,workspace_layout:Vertical)",
            "(workspace_layout : Vertical)",
            "(\n    workspace_mode: OutputBound,\n    workspace_layout: Vertical,\n)",
            "(workspace_mode:Global)",
            "()",
            "",
        ] {
            let new: String = side_by_side(Some(now)).split_whitespace().collect();
            assert!(new.contains("workspace_layout:Horizontal"), "{now:?} became {new:?}");
            assert!(!new.contains("Vertical"), "{now:?} became {new:?}");
            assert_eq!(now.contains("Global"), new.contains("workspace_mode:Global"), "{now:?} became {new:?}");
            assert_eq!(now.contains("wraparound:true"), new.contains("workspace_wraparound:true"));
            assert_eq!(side_by_side(Some(&new)), new, "already side by side: unchanged");
        }
        assert!(side_by_side(None).contains("workspace_layout: Horizontal"));
    }

    #[test]
    fn apps_that_leave_their_title_bar_to_the_desktop_get_its_buttons() {
        assert!(COMP_DEFAULTS.contains(&("decoration_preference", "ServerSide")));
    }

    /// From the system's own defaults, as every new computer has them.
    #[test]
    fn the_mac_style_puts_the_default_workspaces_side_by_side() {
        let config = temp("default-workspaces");
        let root = config.join("cosmic");
        write_defaults(&config, Path::new("/w")).unwrap();
        apply(Style::Mac, &root, false, true).unwrap();
        let w = read_key(&root, "com.system76.CosmicComp", "workspaces").unwrap();
        assert!(w.contains("Horizontal") && !w.contains("Vertical"), "{w}");
        std::fs::remove_dir_all(&config).unwrap();
    }

    /// Every settings file under `dir`, with when it was last replaced.
    fn files(dir: &Path) -> std::collections::BTreeMap<PathBuf, u64> {
        use std::os::unix::fs::MetadataExt;
        let mut found = std::collections::BTreeMap::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                found.extend(files(&path));
            } else {
                found.insert(path.clone(), path.metadata().unwrap().ino());
            }
        }
        found
    }

    #[test]
    fn picking_the_same_style_again_writes_nothing() {
        let config = temp("again");
        let root = config.join("cosmic");
        apply(Style::Mac, &root, true, true).unwrap();
        let before = files(&config);
        apply(Style::Mac, &root, true, true).unwrap();
        assert_eq!(before, files(&config), "every write makes the bar and the apps read their settings again");
        std::fs::remove_dir_all(&config).unwrap();
    }

    #[test]
    fn a_new_style_writes_only_what_differs_and_leaves_nothing_behind() {
        let config = temp("differs");
        let root = config.join("cosmic");
        apply(Style::Mac, &root, true, true).unwrap();
        let before = files(&config);
        apply(Style::Iliada, &root, true, true).unwrap();
        let after = files(&config);
        let kept = after.iter().filter(|(p, ino)| before.get(*p) == Some(ino)).count();
        assert!(kept > after.len() / 4, "only {kept} of {} were left alone", after.len());
        let left: Vec<_> =
            after.keys().filter(|p| p.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.'))).collect();
        assert!(left.is_empty(), "left behind: {left:?}");
        // The same files as on a computer that only ever had this style.
        let fresh = temp("fresh");
        apply(Style::Iliada, &fresh.join("cosmic"), true, false).unwrap();
        for id in [DARK_THEME_ID, LIGHT_THEME_ID, DARK_THEME_BUILDER_ID, LIGHT_THEME_BUILDER_ID] {
            for path in files(&fresh.join("cosmic").join(id)).keys() {
                let here = config.join(path.strip_prefix(&fresh).unwrap());
                assert_eq!(std::fs::read_to_string(&here).ok(), std::fs::read_to_string(path).ok(), "{here:?}");
            }
        }
        std::fs::remove_dir_all(&config).unwrap();
        std::fs::remove_dir_all(&fresh).unwrap();
    }

    #[test]
    fn choosing_light_or_dark_stays_at_sunset() {
        let root = temp("light").join("cosmic");
        write_key(&root, THEME_MODE_ID, 1, "auto_switch", "true").unwrap();
        for dark in [false, true] {
            set_dark(&root, dark).unwrap();
            let mode = Config::with_custom_path(THEME_MODE_ID, 1, root.parent().unwrap().to_owned()).unwrap();
            let mode = ThemeMode::get_entry(&mode).unwrap();
            assert_eq!((mode.is_dark, mode.auto_switch), (dark, false));
        }
        std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_personal_wallpaper_is_recognised() {
        let config = temp("own");
        let root = config.join("cosmic");
        assert!(wallpaper_is_from_a_style(&root), "no setting yet: the system default");
        write_key(
            &root,
            "com.system76.CosmicBackground",
            1,
            "all",
            &iliada_types::cosmic::wallpaper_entry(Path::new("/home/a/me.jpg")),
        )
        .unwrap();
        assert!(!wallpaper_is_from_a_style(&root));
        std::fs::remove_dir_all(&config).unwrap();
    }

    #[test]
    fn defaults_hold_the_default_style_and_wallpaper() {
        let dir = temp("defaults");
        write_defaults(&dir, Path::new("/nix/store/x-wallpapers/share/backgrounds")).unwrap();
        let root = dir.join("cosmic");
        assert!(root.join("com.system76.CosmicTheme.Light.Builder/v2/bg_color").exists());
        let is_dark = std::fs::read_to_string(root.join("com.system76.CosmicTheme.Mode/v1/is_dark")).unwrap();
        assert_eq!(is_dark.trim(), "true");
        let bg = std::fs::read_to_string(root.join("com.system76.CosmicBackground/v1/all")).unwrap();
        assert!(bg.contains("/nix/store/x-wallpapers/share/backgrounds/iliada/dunes.png"), "{bg}");
        assert_eq!(read_key(&root, "com.system76.CosmicTk", "mac_window_buttons").as_deref(), Some("true"));
        // The volume slider ends at 100.
        assert_eq!(read_key(&root, "com.system76.CosmicAudio", "amplification_sink").as_deref(), Some("false"));
        assert!(root.join("com.system76.CosmicPanel/v1/entries").exists());
        assert_eq!(
            std::fs::read_to_string(root.join("com.system76.CosmicComp/v1/mac_shortcuts")).unwrap().trim(),
            "false"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("com.system76.CosmicComp/v1/workspaces")).unwrap().trim(),
            "(workspace_mode:OutputBound,workspace_layout:Vertical,action_on_typing:None,workspace_wraparound:true)"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("com.system76.CosmicComp/v1/cursor_hide_timeout")).unwrap().trim(),
            "None"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
