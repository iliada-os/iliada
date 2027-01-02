//! Every app's icon on the tile Iliada's own icons have, so all in the dock
//! are one size and one shape.
//!
//! Makers draw icons of every kind: a circle that fills its box (Chrome), a
//! cone with a wide margin (VLC), a rounded square of their own. A picture
//! with a shape of its own is set on the tile, as large as it can be; one
//! that is a tile already, or a plain square, becomes the tile. There are two
//! of each: a white one, and a black one for dark mode. The tile has the
//! superellipse (n = 5) and the colours of nix/branding/tools/app_icons.py.

use std::io::Read;
use std::path::Path;

/// Marker in a tile. Presence means the icon is already on one.
pub const TILE_MARK: &str = "id=\"iliada-tile\"";

/// Half the width of the tile, in a box of 256.
const TILE_R: f64 = 104.0;
/// How wide a picture is on the tile, as Chrome's on Iliada's own.
const PICTURE: f64 = 170.0;
const MAX_BYTES: usize = 2 * 1024 * 1024;

/// One icon for light mode and one for dark.
#[derive(Debug, PartialEq, Eq)]
pub struct Tiles {
    pub light: String,
    pub dark: String,
}

/// Where the picture is in its box (0 to 1 across the longer side), and
/// whether it is a tile or a square itself.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shape {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
    is_tile: bool,
}

const WHOLE: Shape = Shape { left: 0.0, top: 0.0, right: 1.0, bottom: 1.0, is_tile: false };

/// `src` on a tile, or `None` when it is on one already, is missing or too
/// large, or is not a picture we can read.
pub fn tiles(src: &Path) -> Option<Tiles> {
    tiles_of(src, &std::fs::read(src).ok()?)
}

/// The same for a picture that was read already; `name` says its kind.
pub fn tiles_of(name: &Path, bytes: &[u8]) -> Option<Tiles> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES || looks_tiled(bytes) {
        return None;
    }
    let mime = mime_of(name, bytes)?;
    Some(wrap_bytes(bytes, mime, shape_of(bytes, mime)))
}

fn shape_of(bytes: &[u8], mime: &str) -> Shape {
    let square = Shape { is_tile: true, ..WHOLE };
    match mime {
        "image/jpeg" => square,
        "image/png" => png_shape(bytes).unwrap_or(WHOLE),
        "image/svg+xml" if std::str::from_utf8(bytes).is_ok_and(svg_has_backdrop) => square,
        _ => WHOLE,
    }
}

pub fn looks_tiled(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_ok_and(|s| s.contains(TILE_MARK))
}

fn mime_of(path: &Path, bytes: &[u8]) -> Option<&'static str> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "svg" => Some("image/svg+xml"),
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "ico" => Some("image/x-icon"),
        _ => sniff(bytes),
    }
}

fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml") {
        Some("image/svg+xml")
    } else {
        None
    }
}

/// Where a PNG has something to see. `None` for PNGs we do not decode
/// (16-bit, palette with transparency, interlaced).
fn png_shape(bytes: &[u8]) -> Option<Shape> {
    let mut chunks = Vec::new();
    let mut pos = 8;
    while pos + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().ok()?) as usize;
        let kind = &bytes[pos + 4..pos + 8];
        let data = bytes.get(pos + 8..pos + 8 + len)?;
        chunks.push((kind, data));
        pos += 12 + len;
    }
    let (_, ihdr) = chunks.iter().find(|(k, _)| *k == b"IHDR")?;
    let width = u32::from_be_bytes(ihdr.get(0..4)?.try_into().ok()?) as usize;
    let height = u32::from_be_bytes(ihdr.get(4..8)?.try_into().ok()?) as usize;
    let (depth, color, interlace) = (*ihdr.get(8)?, *ihdr.get(9)?, *ihdr.get(12)?);
    let has_trns = chunks.iter().any(|(k, _)| *k == b"tRNS");
    // Grey, RGB or palette without a transparency chunk: opaque everywhere.
    let long = width.max(height) as f64;
    if matches!(color, 0 | 2 | 3) && !has_trns {
        let (right, bottom) = (width as f64 / long, height as f64 / long);
        return Some(Shape { right, bottom, is_tile: width == height, ..WHOLE });
    }
    // Only 8-bit grey+alpha and RGBA are decoded; the rest count as shaped.
    let bpp = match (color, depth, interlace) {
        (4, 8, 0) => 2,
        (6, 8, 0) => 4,
        _ => return None,
    };
    if width == 0 || height == 0 || width.checked_mul(height)? > 4096 * 4096 {
        return None;
    }
    let idat: Vec<u8> = chunks.iter().filter(|(k, _)| *k == b"IDAT").flat_map(|(_, d)| d.iter().copied()).collect();
    let stride = width * bpp;
    let mut raw = Vec::with_capacity((stride + 1) * height);
    flate2::read::ZlibDecoder::new(&idat[..]).take(((stride + 1) * height) as u64).read_to_end(&mut raw).ok()?;
    if raw.len() < (stride + 1) * height {
        return None;
    }
    let mut prev = vec![0u8; stride];
    let mut row = vec![0u8; stride];
    let mut alphas = vec![false; width * height];
    for y in 0..height {
        let line = &raw[y * (stride + 1)..(y + 1) * (stride + 1)];
        unfilter(line[0], &line[1..], &prev, &mut row, bpp)?;
        for x in 0..width {
            // A faint shadow is not part of the picture.
            alphas[y * width + x] = row[x * bpp + bpp - 1] > 100;
        }
        std::mem::swap(&mut prev, &mut row);
    }
    let solid = |x: usize, y: usize| alphas[y * width + x];
    let left = (0..width).find(|x| (0..height).any(|y| solid(*x, y)))?;
    let right = (0..width).rfind(|x| (0..height).any(|y| solid(*x, y)))?;
    let top = (0..height).find(|y| (0..width).any(|x| solid(x, *y)))?;
    let bottom = (0..height).rfind(|y| (0..width).any(|x| solid(x, *y)))?;
    // A tile has straight sides: the middle three fifths of each is solid
    // just inside it. A circle's are not, nor a cone's.
    let (w, h) = (right - left + 1, bottom - top + 1);
    let inset = w.max(h) / 40;
    let straight = |a: usize, len: usize, at: &dyn Fn(usize) -> bool| (a + len / 5..a + len - len / 5).all(at);
    let is_tile = w.abs_diff(h) * 12 <= w.max(h)
        && w > 2 * inset
        && h > 2 * inset
        && straight(left, w, &|x| solid(x, top + inset) && solid(x, bottom - inset))
        && straight(top, h, &|y| solid(left + inset, y) && solid(right - inset, y));
    let part = |n: usize| n as f64 / long;
    Some(Shape { left: part(left), top: part(top), right: part(right + 1), bottom: part(bottom + 1), is_tile })
}

fn unfilter(kind: u8, line: &[u8], prev: &[u8], out: &mut [u8], bpp: usize) -> Option<()> {
    for i in 0..line.len() {
        let a = if i >= bpp { out[i - bpp] } else { 0 };
        let b = prev[i];
        let c = if i >= bpp { prev[i - bpp] } else { 0 };
        let pred = match kind {
            0 => 0,
            1 => a,
            2 => b,
            3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
            4 => {
                let p = i16::from(a) + i16::from(b) - i16::from(c);
                let (pa, pb, pc) = ((p - i16::from(a)).abs(), (p - i16::from(b)).abs(), (p - i16::from(c)).abs());
                if pa <= pb && pa <= pc {
                    a
                } else if pb <= pc {
                    b
                } else {
                    c
                }
            }
            _ => return None,
        };
        out[i] = line[i].wrapping_add(pred);
    }
    Some(())
}

/// Does the SVG paint a backdrop over its whole box first: a
/// `<rect>` the size of the view box? A rounded one counts too.
fn svg_has_backdrop(svg: &str) -> bool {
    let body = match (svg.find("<defs"), svg.find("</defs>")) {
        (Some(a), Some(b)) if b > a => format!("{}{}", &svg[..a], &svg[b..]),
        _ => svg.to_string(),
    };
    let Some(root) = body.find("<svg").and_then(|i| body[i..].find('>').map(|j| &body[i..i + j])) else {
        return false;
    };
    let (vw, vh) = match attr(root, "viewBox") {
        Some(vb) => {
            let n: Vec<f64> = vb.split([' ', ',']).filter_map(|v| v.parse().ok()).collect();
            if n.len() != 4 {
                return false;
            }
            (n[2], n[3])
        }
        None => match (num(attr(root, "width")), num(attr(root, "height"))) {
            (Some(w), Some(h)) => (w, h),
            _ => return false,
        },
    };
    let shapes = ["<rect", "<path", "<circle", "<ellipse", "<polygon", "<polyline", "<line", "<image", "<use", "<text"];
    let Some((at, tag)) = shapes.iter().filter_map(|t| body.find(t).map(|i| (i, *t))).min_by_key(|(i, _)| *i) else {
        return false;
    };
    if tag != "<rect" {
        return false;
    }
    let el = &body[at..body[at..].find('>').map_or(body.len(), |j| at + j)];
    let covers = |v: Option<&str>, full: f64| v == Some("100%") || num(v).is_some_and(|n| (n - full).abs() < 0.5);
    let at_origin = |v: Option<&str>| v.is_none() || num(v) == Some(0.0);
    let round = num(attr(el, "rx")).unwrap_or(0.0).max(num(attr(el, "ry")).unwrap_or(0.0));
    round < vw * 0.3
        && at_origin(attr(el, "x"))
        && at_origin(attr(el, "y"))
        && covers(attr(el, "width"), vw)
        && covers(attr(el, "height"), vh)
}

fn attr<'a>(el: &'a str, name: &str) -> Option<&'a str> {
    for q in ['"', '\''] {
        let key = format!(" {name}={q}");
        if let Some(i) = el.find(&key) {
            let rest = &el[i + key.len()..];
            return rest.find(q).map(|j| &rest[..j]);
        }
    }
    None
}

fn num(v: Option<&str>) -> Option<f64> {
    v?.trim().trim_end_matches("px").parse().ok()
}

/// For an app that brought no picture: a plain window on the tile.
pub fn plain_window() -> Tiles {
    const WINDOW: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect x="13" y="16" width="38" height="32" rx="5" fill="#3B6EA8"/><path d="M13 25V21a5 5 0 0 1 5-5h28a5 5 0 0 1 5 5v4z" fill="#28507F"/><circle cx="18.5" cy="20.5" r="1.6" fill="#FBF7EF"/><circle cx="23.5" cy="20.5" r="1.6" fill="#FBF7EF"/><circle cx="28.5" cy="20.5" r="1.6" fill="#FBF7EF"/></svg>"##;
    wrap_bytes(WINDOW.as_bytes(), "image/svg+xml", WHOLE)
}

fn wrap_bytes(bytes: &[u8], mime: &str, shape: Shape) -> Tiles {
    let href = format!("data:{mime};base64,{}", base64(bytes));
    // A tile of its own goes a little over ours, so no gap shows at an edge.
    let wide = if shape.is_tile { 2.0 * TILE_R + 4.0 } else { PICTURE };
    let side = wide / (shape.right - shape.left).max(shape.bottom - shape.top).max(0.05);
    let x = 128.0 - side * (shape.left + shape.right) / 2.0;
    let y = 128.0 - side * (shape.top + shape.bottom) / 2.0;
    // xMinYMin: a picture that is not square starts at its box's corner, as
    // `shape` counts.
    let picture = format!(
        r#"<image href="{href}" x="{x:.1}" y="{y:.1}" width="{side:.1}" height="{side:.1}" preserveAspectRatio="{}"/>"#,
        if shape == WHOLE { "xMidYMid meet" } else { "xMinYMin meet" }
    );
    Tiles {
        light: tile(&picture, ["#FFFFFF", "#F7F8FA", "#E1E5EB"], 1.0, 0.16),
        dark: tile(&picture, ["#2A2D34", "#15171B", "#060708"], 0.55, 0.22),
    }
}

fn tile(picture: &str, [top, middle, foot]: [&str; 3], shine: f64, shade: f64) -> String {
    let sq = squircle_d(128.0, 128.0, TILE_R);
    let rim = squircle_d(128.0, 128.0, TILE_R - 1.5);
    let shadow: String = [(8.0, 2.0), (6.0, 1.0), (4.0, 0.0), (2.0, 1.0)]
        .into_iter()
        .map(|(down, more)| {
            format!(
                r##"<path fill="#000" fill-opacity=".07" d="{}"/>"##,
                squircle_d(128.0, 128.0 + down, TILE_R + more)
            )
        })
        .collect();
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256">
  <title>app icon</title>
  <defs>
    <linearGradient id="t" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{top}"/><stop offset=".55" stop-color="{middle}"/><stop offset="1" stop-color="{foot}"/></linearGradient>
    <linearGradient id="e" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity="{shine}"/><stop offset=".35" stop-color="#fff" stop-opacity=".08"/><stop offset="1" stop-color="#000" stop-opacity="{shade}"/></linearGradient>
    <clipPath id="iliada-tile"><path d="{sq}"/></clipPath>
  </defs>
  {shadow}
  <path fill="url(#t)" d="{sq}"/>
  <g clip-path="url(#iliada-tile)">{picture}</g>
  <path fill="none" stroke="url(#e)" stroke-width="3" d="{rim}"/>
</svg>
"##
    )
}

/// Superellipse n = 5, same geometry as `nix/branding/tools/generate.py`.
fn squircle_d(cx: f64, cy: f64, r: f64) -> String {
    const N: f64 = 5.0;
    const SEG: usize = 48;
    let mut pts = [(0.0, 0.0); SEG];
    for (i, p) in pts.iter_mut().enumerate() {
        let t = 2.0 * std::f64::consts::PI * i as f64 / SEG as f64;
        let c = t.cos();
        let s = t.sin();
        *p = (cx + r * c.abs().powf(2.0 / N).copysign(c), cy + r * s.abs().powf(2.0 / N).copysign(s));
    }
    let mut d = format!("M{:.2} {:.2} ", pts[0].0, pts[0].1);
    for i in 0..SEG {
        let p0 = pts[(i + SEG - 1) % SEG];
        let p1 = pts[i];
        let p2 = pts[(i + 1) % SEG];
        let p3 = pts[(i + 2) % SEG];
        let c1 = (p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0);
        let c2 = (p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0);
        d.push_str(&format!("C{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} ", c1.0, c1.1, c2.0, c2.1, p2.0, p2.1));
    }
    d.push('Z');
    d
}

fn base64(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    let mut i = 0;
    while i + 3 <= data.len() {
        let n = (u32::from(data[i]) << 16) | (u32::from(data[i + 1]) << 8) | u32::from(data[i + 2]);
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(T[((n >> 6) & 63) as usize] as char);
        out.push(T[(n & 63) as usize] as char);
        i += 3;
    }
    match data.len() - i {
        1 => {
            let n = u32::from(data[i]) << 16;
            out.push(T[((n >> 18) & 63) as usize] as char);
            out.push(T[((n >> 12) & 63) as usize] as char);
            out.push_str("==");
        }
        2 => {
            let n = (u32::from(data[i]) << 16) | (u32::from(data[i + 1]) << 8);
            out.push(T[((n >> 18) & 63) as usize] as char);
            out.push(T[((n >> 12) & 63) as usize] as char);
            out.push(T[((n >> 6) & 63) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A minimal 8-bit RGBA PNG, `w` by `h`.
    fn png(w: u32, h: u32, px: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        use std::io::Write;
        let mut raw = Vec::new();
        for y in 0..h {
            raw.push(0);
            for x in 0..w {
                raw.extend_from_slice(&px(x, y));
            }
        }
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&raw).unwrap();
        let idat = z.finish().unwrap();
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        for (kind, data) in [(&b"IHDR"[..], &ihdr[..]), (b"IDAT", &idat[..]), (b"IEND", &[][..])] {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            out.extend_from_slice(&[0, 0, 0, 0]); // CRC is not checked
        }
        out
    }

    /// A picture `n` wide where `solid` says there is something to see.
    fn drawn(n: u32, solid: impl Fn(f64, f64) -> bool) -> Vec<u8> {
        let at = |i: u32| (f64::from(i) + 0.5) / f64::from(n);
        png(n, n, |x, y| [200, 40, 40, if solid(at(x), at(y)) { 255 } else { 0 }])
    }

    #[test]
    fn every_icon_gets_the_same_tile_white_and_black() {
        let d = tempfile::tempdir().unwrap();
        let of = |name: &str, bytes: &[u8]| {
            let p = d.path().join(name);
            fs::write(&p, bytes).unwrap();
            tiles(&p)
        };
        let round = of("round.png", &drawn(64, |x, y| (x - 0.5).hypot(y - 0.5) < 0.5)).unwrap();
        for t in [&round.light, &round.dark] {
            assert!(t.contains(TILE_MARK) && t.contains("data:image/png;base64,"));
            assert!(t.contains("width=\"170.0\""), "large on its tile, not a small circle");
        }
        assert!(round.light.contains("#FFFFFF") && !round.dark.contains("#FFFFFF"), "black in dark mode");
        assert!(of("again.svg", round.light.as_bytes()).is_none(), "tiles are not put on tiles");
        assert!(of("empty.svg", b"").is_none());
        let glyph = of("glyph.svg", b"<svg viewBox='0 0 16 16'><circle cx='8' cy='8' r='6'/></svg>").unwrap();
        assert!(glyph.light.contains("width=\"170.0\""));
        // A square one, with sharp or round corners, is the tile.
        for rx in ["0", "10"] {
            let svg = format!(r#"<svg viewBox="0 0 48 48"><rect width="48" height="48" rx="{rx}"/></svg>"#);
            assert!(of("square.svg", svg.as_bytes()).unwrap().light.contains("width=\"212.0\""), "{rx}");
        }
    }

    #[test]
    fn a_wide_margin_does_not_make_an_icon_small() {
        // The same circle, with a quarter of the box empty on each side.
        let s = png_shape(&drawn(64, |x, y| (x - 0.5).hypot(y - 0.5) < 0.25)).unwrap();
        assert_eq!((s.left, s.right, s.is_tile), (0.25, 0.75, false));
        let t = wrap_bytes(b"x", "image/png", s).light;
        assert!(t.contains(r#"x="-42.0" y="-42.0" width="340.0""#), "{t}");
    }

    #[test]
    fn a_tile_of_ones_own_is_told_from_other_shapes() {
        let is_tile = |solid: fn(f64, f64) -> bool| png_shape(&drawn(80, solid)).unwrap().is_tile;
        assert!(is_tile(|_, _| true));
        // A rounded square with a margin.
        assert!(is_tile(|x, y| {
            let (x, y) = (((x - 0.5).abs() - 0.3).max(0.0), ((y - 0.5).abs() - 0.3).max(0.0));
            x.hypot(y) < 0.1
        }));
        assert!(!is_tile(|x, y| (x - 0.5).hypot(y - 0.5) < 0.5), "a circle");
        assert!(!is_tile(|x, y| (x - 0.5).abs() < y / 2.0), "a cone");
        assert!(!is_tile(|_, y| (y - 0.5).abs() < 0.2), "a wide bar");
        assert!(png_shape(&drawn(8, |_, _| false)).is_none(), "nothing to see");
    }

    #[test]
    fn png_filters_are_undone_before_reading_the_picture() {
        // One row each of Sub, Up, Average and Paeth on a 2x4 RGBA image;
        // every pixel decodes to opaque.
        let row = |f: u8, px: [u8; 8]| [&[f][..], &px[..]].concat();
        let raw = [
            row(1, [9, 9, 9, 255, 0, 0, 0, 0]),
            row(2, [0, 0, 0, 0, 0, 0, 0, 0]),
            row(3, [5, 5, 5, 128, 0, 0, 0, 0]),
            row(4, [0, 0, 0, 0, 0, 0, 0, 0]),
        ]
        .concat();
        let mut out = vec![0u8; 8];
        let mut prev = vec![0u8; 8];
        let mut alphas = Vec::new();
        for line in raw.chunks(9) {
            unfilter(line[0], &line[1..], &prev, &mut out, 4).unwrap();
            alphas.push((out[3], out[7]));
            prev.copy_from_slice(&out);
        }
        assert_eq!(alphas, [(255, 255), (255, 255), (255, 255), (255, 255)]);
    }

    #[test]
    fn base64_matches_the_alphabet() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foob"), "Zm9vYg==");
        assert_eq!(base64(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
