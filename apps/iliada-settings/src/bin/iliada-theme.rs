//! Iliada's looks (see iliada_settings::style).
//!
//!   iliada-theme <dir> <wallpapers>     write the system defaults under
//!                                       <dir>/cosmic: the default style, dark
//!                                       mode, the top bar and dock, and the
//!                                       wallpaper (from <wallpapers>, the
//!                                       built share/backgrounds)
//!   iliada-theme --apply <style> [--keep-wallpaper]
//!                                       give this person a style now:
//!                                       iliada, cosmic, classic or mac
//!   iliada-theme --accent <colour>      another accent colour (blue, green,
//!                                       ...; default: the style's own)
//!   iliada-theme --icons                the icons for dark or light mode,
//!                                       whichever is on now

use std::path::Path;

use iliada_settings::style::{self, Style};

const USAGE: &str = "usage: iliada-theme <dir> <wallpapers> | iliada-theme --apply iliada|cosmic|classic|mac [--keep-wallpaper] | iliada-theme --accent <colour> | iliada-theme --icons";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["--apply", id, rest @ ..] => {
            let style = Style::from_id(id).ok_or(USAGE)?;
            let keep = match rest {
                [] => false,
                ["--keep-wallpaper"] => true,
                _ => return Err(USAGE.into()),
            };
            let root = style::user_config_root();
            style::apply(
                style,
                &root,
                !keep && style::wallpaper_is_from_a_style(&root),
                style::mac_behaviour_wanted(&root),
            )
        }
        ["--accent", colour] => style::apply_accent(colour, &style::user_config_root()),
        ["--icons"] => style::icons_follow_mode(&style::user_config_root()),
        [dir, wallpapers] => style::write_defaults(Path::new(dir), Path::new(wallpapers)),
        _ => Err(USAGE.into()),
    }
}
