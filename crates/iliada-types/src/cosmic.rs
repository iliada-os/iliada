//! COSMIC's settings files, written so the running desktop sees each change
//! once and whole.

use std::io::Result;
use std::path::Path;

/// Light or dark, and whether it follows the sun.
pub const THEME_MODE: &str = "com.system76.CosmicTheme.Mode";

/// Write `value` to `<root>/<id>/v<version>/<key>` the way cosmic-config
/// does (with the atomicwrites crate): written in a `.atomicwrite…`
/// subfolder, then moved into place. Programs watching the settings (the
/// panel, the wallpaper) see that move as the new value; they skip
/// `.atomicwrite` files, and ignore a rename within the same folder.
/// Written in place instead, they can read the file while it is empty.
///
/// A key that already holds `value` is left alone: every write makes the
/// bar, the dock and each open app read their settings again.
pub fn write_key(root: &Path, id: &str, version: u64, key: &str, value: &str) -> Result<()> {
    let dir = root.join(id).join(format!("v{version}"));
    if std::fs::read_to_string(dir.join(key)).is_ok_and(|now| now == value) {
        return Ok(());
    }
    let tmp_dir = dir.join(format!(".atomicwrite-iliada-{}", std::process::id()));
    std::fs::create_dir_all(&tmp_dir)?;
    let tmp = tmp_dir.join(key);
    std::fs::write(&tmp, value)?;
    let moved = std::fs::rename(&tmp, dir.join(key));
    let _ = std::fs::remove_dir(&tmp_dir);
    moved
}

/// COSMIC's wallpaper entry for every screen, showing `path`.
pub fn wallpaper_entry(path: &Path) -> String {
    format!(
        "(\n    output: \"all\",\n    source: Path({:?}),\n    filter_by_theme: false,\n    rotation_frequency: 3600,\n    filter_method: Lanczos,\n    scaling_mode: Zoom,\n    sampling_method: Alphanumeric,\n)\n",
        path.to_string_lossy()
    )
}

/// Light or dark, chosen by the person: it stays so at sunrise and sunset.
/// `root` is the `cosmic` folder in the person's settings.
pub fn set_dark(root: &Path, dark: bool) -> Result<()> {
    write_key(root, THEME_MODE, 1, "auto_switch", "false")?;
    write_key(root, THEME_MODE, 1, "is_dark", if dark { "true" } else { "false" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_of_dark_or_light_stays_and_is_never_half_written() {
        let root = std::env::temp_dir().join(format!("iliada-cosmic-test-{}", std::process::id()));
        let dir = root.join(THEME_MODE).join("v1");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("auto_switch"), "true").unwrap();
        std::fs::write(dir.join("is_dark"), "false").unwrap();
        // Someone reading the old file while it changes still has all of it:
        // the new one takes its place.
        let mut old = std::fs::File::open(dir.join("is_dark")).unwrap();
        set_dark(&root, true).unwrap();
        let mut held = String::new();
        std::io::Read::read_to_string(&mut old, &mut held).unwrap();
        assert_eq!(held, "false");
        assert_eq!(std::fs::read_to_string(dir.join("is_dark")).unwrap(), "true");
        assert_eq!(std::fs::read_to_string(dir.join("auto_switch")).unwrap(), "false");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "nothing left behind");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
