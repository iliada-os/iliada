//! The Iliada `.app` bundle format.
//!
//! ```text
//! Name.app/
//!   Contents/
//!     Info.toml          identity, entry point, isolation tier,  (Info)
//!                        and [search] for a Search extension
//!     Permissions.toml   capabilities the app may *ask* for      (Permissions)
//!     Intents.toml       actions it offers Homer (optional)     (intents)
//!     Provenance.toml    where every byte came from              (Provenance)
//!     Executables/       launcher entry points (what the shell runs)
//!     Libraries/         shared libraries bundled from dependencies
//!     Root/              the upstream FHS tree, verbatim (mounted at / in the micro-VM)
//!     Resources/         icons, .desktop files, localisations
//! ```
//!
//! A bundle is *data*: nothing in it is trusted until validated, and the
//! permission manifest is an upper bound — declaring a capability never grants
//! it, it only allows the app to prompt for it.

pub mod control;
pub mod decisions;
mod error;
mod info;
pub mod intents;
mod layout;
mod permissions;
pub mod policy;
pub mod processor;
mod provenance;
pub mod search;
pub mod trash;

pub use error::BundleError;
pub use info::{Info, IsolationTier};
pub use layout::{Bundle, BundleLayout};
pub use permissions::{CLOSED_AT_ONCE, DEVELOPER_PURPOSE, INFERRED_PURPOSE, PermissionRequest, Permissions};
pub use provenance::{LibraryRecord, PackageRecord, PackageRole, Provenance, ResolutionStatus, SourceRecord};

/// "Monday 2026-12-28 14:05": without the day, "on Friday" means nothing.
pub fn day_and_time() -> String {
    chrono::Local::now().format("%A %Y-%m-%d %H:%M").to_string()
}

/// What an app's desktop entry is named before its id: `iliada-<id>.desktop`
/// (iliada-appd exports it).
pub const DESKTOP_ENTRY_PREFIX: &str = "iliada-";

/// An app's desktop entry id: `iliada-<id>`. The dock, the app library and
/// window switching find an app's name and icon by it, so a sandboxed app's
/// windows carry it too (iliada-run gives it to the compositor).
pub fn desktop_entry_id(app_id: &str) -> String {
    format!("{DESKTOP_ENTRY_PREFIX}{app_id}")
}

/// Where iliada-appd puts what the desktop shows of the apps.
pub const DESKTOP_EXPORT: &str = "/var/lib/iliada-desktop";

/// The icon to show for an app, as the dock does: the name of its tile in the
/// icon theme, or its own picture (a path) when it has no tile.
pub fn desktop_icon(bundle: &Bundle, export: &std::path::Path) -> Option<String> {
    let name = desktop_entry_id(bundle.info.id.as_str());
    if export.join("icons/hicolor/scalable/apps").join(format!("{name}.svg")).is_file() {
        return Some(name);
    }
    own_picture(bundle).map(|p| p.display().to_string())
}

/// An app's own picture: the one its manifest names, or else the one among
/// its files that is called like its program (VLC's).
pub fn own_picture(bundle: &Bundle) -> Option<std::path::PathBuf> {
    let contents = bundle.layout.contents();
    let named = bundle.info.icon.as_ref().map(|i| contents.join(i));
    let icons = contents.join("Root/usr/share/icons/hicolor");
    let program = &bundle.info.executable;
    let among_its_files =
        ["512x512/apps", "256x256/apps", "128x128/apps", "96x96/apps", "64x64/apps", "48x48/apps", "scalable/apps"]
            .into_iter()
            .flat_map(|size| ["png", "svg"].map(|ext| icons.join(size).join(format!("{program}.{ext}"))));
    named.into_iter().chain(among_its_files).find(|p| p.is_file())
}

#[cfg(test)]
mod desktop_entry_tests {
    use super::*;

    #[test]
    fn an_app_is_shown_by_its_tile_when_it_has_one() {
        let dir = tempfile::tempdir().unwrap();
        let layout = BundleLayout::in_dir(dir.path(), "Chat");
        layout.create_dirs().unwrap();
        let info: Info = toml::from_str(
            "id = \"com.chat.app\"\nname = \"Chat\"\nversion = \"1\"\nexecutable = \"chat\"\nicon = \"Resources/chat.png\"\nruntime = \"iliada-base-1\"\nisolation = \"namespace\"\n",
        )
        .unwrap();
        std::fs::write(layout.executables().join("chat"), "").unwrap();
        std::fs::write(layout.resources().join("chat.png"), "x").unwrap();
        Bundle::write_manifests(&layout, &info, &Permissions::default(), None).unwrap();
        let app = Bundle::open(layout.root()).unwrap();
        let own = layout.resources().join("chat.png");
        assert_eq!(desktop_icon(&app, dir.path()), Some(own.display().to_string()), "before the dock has it");
        let tiles = dir.path().join("icons/hicolor/scalable/apps");
        std::fs::create_dir_all(&tiles).unwrap();
        std::fs::write(tiles.join("iliada-com.chat.app.svg"), "").unwrap();
        assert_eq!(desktop_icon(&app, dir.path()).as_deref(), Some("iliada-com.chat.app"));
    }

    #[test]
    fn an_app_without_a_named_icon_has_the_one_among_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let layout = BundleLayout::in_dir(dir.path(), "VLC");
        layout.create_dirs().unwrap();
        let info: Info = toml::from_str(
            "id = \"org.debian.vlc-bin\"\nname = \"VLC\"\nversion = \"1\"\nexecutable = \"vlc\"\nruntime = \"iliada-base-1\"\nisolation = \"namespace\"\n",
        )
        .unwrap();
        std::fs::write(layout.executables().join("vlc"), "").unwrap();
        Bundle::write_manifests(&layout, &info, &Permissions::default(), None).unwrap();
        let app = Bundle::open(layout.root()).unwrap();
        assert_eq!(own_picture(&app), None);
        let icons = layout.contents().join("Root/usr/share/icons/hicolor");
        for size in ["48x48", "256x256"] {
            std::fs::create_dir_all(icons.join(size).join("apps")).unwrap();
            std::fs::write(icons.join(size).join("apps/vlc.png"), "x").unwrap();
        }
        assert_eq!(own_picture(&app), Some(icons.join("256x256/apps/vlc.png")), "the largest");
    }

    #[test]
    fn desktop_entry_id_is_the_exported_file_name() {
        assert_eq!(
            super::desktop_entry_id("org.debian.google-chrome-stable"),
            "iliada-org.debian.google-chrome-stable"
        );
    }
}
