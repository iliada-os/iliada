//! Icons in one colour, as people can choose in Settings, Appearance.
//!
//! An icon on Iliada's tile (nix/branding/tools/app_icons.py, and
//! crates/iliada-appd/src/icon.rs for apps people install) keeps its drawing
//! and its light and shade; only the colour changes. A filter does it, so a
//! maker's own picture inside the tile changes too.

/// A colour, 0 to 1.
pub type Colour = [f32; 3];

/// `svg` in `colour`, on a nearly black tile with a hint of it. `None` when
/// it is not on Iliada's tile: such an icon stays as it is.
pub fn tinted(svg: &str, colour: Colour) -> Option<String> {
    // The tile is the gradient "t" and its rim the gradient "e".
    let start = svg.find("<linearGradient id=\"t\"")?;
    let end = start + svg[start..].find("</linearGradient>")? + "</linearGradient>".len();
    let after = end + svg[end..].find("</defs>")?;
    let body = after + "</defs>".len();
    let close = svg.rfind("</svg>")?;
    let stop = |at: &str, share: f32| {
        // The brighter the tile's part, the more of the colour.
        let part = colour.map(|c| (0.02 + share * (0.35 + 0.65 * c)) * 255.0);
        format!(r#"<stop offset="{at}" stop-color="{}"/>"#, hex(part))
    };
    let tile = format!(
        r#"<linearGradient id="t" x1="0" y1="0" x2="0" y2="1">{}{}{}</linearGradient>"#,
        stop("0", 0.20),
        stop(".55", 0.10),
        stop("1", 0.02)
    );
    // The tile and its rim have their colours already: only the drawing goes
    // through the filter, which is all between them.
    let (_, tile_end) = path_with(svg, body, "fill=\"url(#t)\"")?;
    let (rim_at, _) = path_with(svg, tile_end, "stroke=\"url(#e)\"")?;
    // Something else between them that only looks like Iliada's tile.
    if rim_at < tile_end || close < rim_at {
        return None;
    }
    // From dark to light: black, the colour, and the colour nearly white.
    let table = |i: usize| format!("0 {:.3} {:.3}", colour[i] * 0.92, 0.72 + 0.28 * colour[i]);
    let filter = format!(
        concat!(
            r#"<filter id="one" x="0" y="0" width="256" height="256" filterUnits="userSpaceOnUse" color-interpolation-filters="sRGB">"#,
            r#"<feColorMatrix values=".3 .59 .11 0 0 .3 .59 .11 0 0 .3 .59 .11 0 0 0 0 0 1 0"/><feComponentTransfer>"#,
            r#"<feFuncR type="table" tableValues="{}"/><feFuncG type="table" tableValues="{}"/><feFuncB type="table" tableValues="{}"/>"#,
            "</feComponentTransfer></filter>"
        ),
        table(0),
        table(1),
        table(2)
    );
    Some(format!(
        "{}{tile}{}{filter}{}<g filter=\"url(#one)\">{}</g>{}",
        &svg[..start],
        &svg[end..after],
        &svg[after..tile_end],
        &svg[tile_end..rim_at],
        &svg[rim_at..close + "</svg>".len()],
    ))
}

/// Where the `<path …/>` with this attribute starts and ends, after `from`.
fn path_with(svg: &str, from: usize, attribute: &str) -> Option<(usize, usize)> {
    let at = from + svg[from..].rfind(attribute)?;
    let start = svg[..at].rfind("<path")?;
    Some((start, at + svg[at..].find("/>")? + 2))
}

fn hex(rgb: [f32; 3]) -> String {
    let [r, g, b] = rgb.map(|c| c.round().clamp(0.0, 255.0) as u8);
    format!("#{r:02X}{g:02X}{b:02X}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORANGE: Colour = [1.0, 0.55, 0.1];

    /// Every icon of ours, and Chrome's and the other makers'.
    #[test]
    fn every_icon_on_the_tile_can_be_one_colour() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../nix/branding/dark-icons");
        let mut seen = 0;
        for file in std::fs::read_dir(dir).unwrap() {
            let path = file.unwrap().path();
            let svg = std::fs::read_to_string(&path).unwrap();
            let one = tinted(&svg, ORANGE).unwrap_or_else(|| panic!("{path:?} is not on the tile"));
            assert_eq!(one.matches("id=\"t\"").count(), 1);
            // The drawing is inside the filter, the tile and its rim outside.
            let (before, rest) = one.split_once("<g filter=\"url(#one)\">").unwrap();
            assert!(before.contains("fill=\"url(#t)\"") && !rest.contains("fill=\"url(#t)\""), "{path:?}");
            assert!(rest.rfind("</g>").unwrap() < rest.rfind("stroke=\"url(#e)\"").unwrap(), "{path:?}");
            assert_ne!(one, tinted(&svg, [0.2, 0.5, 1.0]).unwrap());
            seen += 1;
        }
        assert!(seen > 20, "{seen}");
    }

    #[test]
    fn an_icon_that_is_not_on_the_tile_stays() {
        assert_eq!(tinted("<svg><circle r=\"4\"/></svg>", ORANGE), None);
        assert_eq!(tinted("", ORANGE), None);
        // One path with both the tile's colour and the rim's.
        let odd = concat!(
            r#"<svg><defs><linearGradient id="t"></linearGradient></defs>"#,
            r#"<path fill="url(#t)" d="M0 0/>" stroke="url(#e)"/></svg>"#
        );
        assert_eq!(tinted(odd, ORANGE), None);
    }
}
