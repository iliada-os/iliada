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
//!   iliada-theme --icons [<word>...]    how icons look: colour, dark, or a
//!                                       colour for all of Iliada's apps
//!                                       (accent, orange, graphite, ...);
//!                                       every-app or iliada-apps. With no
//!                                       word: as chosen, for the mode on now
//!   iliada-theme --icons keep|change <app>
//!                                       this app keeps its own colours, or
//!                                       changes with the others

use std::path::Path;

use iliada_settings::icons;
use iliada_settings::style::{self, Style};

const USAGE: &str = "usage: iliada-theme <dir> <wallpapers> | iliada-theme --apply iliada|cosmic|classic|mac [--keep-wallpaper] | iliada-theme --accent <colour> | iliada-theme --icons [<word>...] | iliada-theme --icons keep|change <app>";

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
        ["--icons"] => style::refresh_icons(&style::user_config_root()),
        ["--icons", how @ ("keep" | "change"), app] => {
            let root = style::user_config_root();
            let mut choice = icons::choice(&root);
            let apps = icons::apps();
            let app = icons::named(&apps, app).ok_or_else(|| format!("no app here is called {app}"))?;
            if *how == "keep" {
                choice.keep.insert(app.icon.clone());
            } else {
                choice.keep.remove(&app.icon);
            }
            style::choose_icons(&root, &choice)?;
            println!("{}", app.name);
            Ok(())
        }
        ["--icons", words @ ..] => {
            let root = style::user_config_root();
            let mut choice = icons::choice(&root);
            if let Some(unknown) = words.iter().find(|w| !choice.say(w)) {
                return Err(format!("{unknown}: icons can be colour, dark or {}", icons::COLOURS.join(", ")).into());
            }
            style::choose_icons(&root, &choice)
        }
        [dir, wallpapers] => style::write_defaults(Path::new(dir), Path::new(wallpapers)),
        _ => Err(USAGE.into()),
    }
}
