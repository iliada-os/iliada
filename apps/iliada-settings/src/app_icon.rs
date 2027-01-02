//! An app's icon as the dock shows it, for apps that are not on this computer
//! yet: on a tile, white or black as the icon theme's own.

use std::path::{Path, PathBuf};

use cosmic::widget::icon::{self, Handle};
use iliada_appd::icon::{Tiles, tiles_of};
use iliada_search::agora::black_tiles;

/// One picture for light mode and one for dark.
#[derive(Debug, Clone)]
pub struct AppIcon {
    light: Handle,
    dark: Handle,
}

fn tiles(bytes: &[u8], svg: bool) -> Option<Tiles> {
    tiles_of(Path::new(if svg { "icon.svg" } else { "icon.png" }), bytes)
}

impl AppIcon {
    pub fn new(bytes: Vec<u8>, svg: bool) -> Self {
        match tiles(&bytes, svg) {
            Some(t) => Self {
                light: icon::from_svg_bytes(t.light.into_bytes()),
                dark: icon::from_svg_bytes(t.dark.into_bytes()),
            },
            // On a tile already, or nothing we can read.
            None => {
                let own = if svg { icon::from_svg_bytes(bytes) } else { icon::from_raster_bytes(bytes) };
                Self { light: own.clone(), dark: own }
            }
        }
    }

    pub fn handle(&self) -> Handle {
        if black_tiles(&cosmic::icon_theme::default()) { self.dark.clone() } else { self.light.clone() }
    }
}

/// Keep the tiles of the picture `file` beside it, for Search.
pub fn keep_tiles(file: &Path, bytes: &[u8], svg: bool) {
    let Some(tiles) = tiles(bytes, svg) else { return };
    for (kind, text) in [("light", tiles.light), ("dark", tiles.dark)] {
        let path = tile_beside(file, kind);
        if std::fs::read(&path).ok().as_deref() != Some(text.as_bytes()) {
            let part = path.with_extension("part");
            if std::fs::write(&part, text).is_ok() {
                let _ = std::fs::rename(&part, &path);
            }
        }
    }
}

/// `org.x.png` → `org.x.light.svg`.
fn tile_beside(file: &Path, kind: &str) -> PathBuf {
    file.with_extension(format!("{kind}.svg"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iliada_search::agora::for_theme;

    #[test]
    fn search_finds_the_tiles_agora_keeps() {
        let dir = std::env::temp_dir().join(format!("iliada-tiles-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("org.x.app.svg");
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><circle cx="4" cy="4" r="4"/></svg>"#;
        keep_tiles(&file, svg, true);
        let light = dir.join("org.x.app.light.svg");
        assert!(light.is_file());
        assert_eq!(for_theme(&light, "Cosmic"), light);
        let dark = for_theme(&light, "IliadaDark");
        assert_eq!(dark, dir.join("org.x.app.dark.svg"));
        assert_ne!(std::fs::read(&light).unwrap(), std::fs::read(&dark).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
