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

#[cfg(test)]
mod desktop_entry_tests {
    #[test]
    fn desktop_entry_id_is_the_exported_file_name() {
        assert_eq!(
            super::desktop_entry_id("org.debian.google-chrome-stable"),
            "iliada-org.debian.google-chrome-stable"
        );
    }
}
