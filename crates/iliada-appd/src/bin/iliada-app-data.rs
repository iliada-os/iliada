//! Each person's own service: an app's data and permission answers go to
//! the Trash with the app, and come back with it (see `iliada_appd::appdata`).

use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use clap::Parser;
use iliada_appd::appdata::{self, Paths, PermissionsFile};

#[derive(Parser, Debug)]
#[command(name = "iliada-app-data", version, about = "Move an app's data to the Trash with the app")]
struct Cli {
    #[arg(long, default_value = "/Applications")]
    applications: PathBuf,
    /// Look once and exit instead of watching.
    #[arg(long)]
    once: bool,
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let cli = Cli::parse();
    let paths = Paths::for_this_person(cli.applications)?;
    let language =
        ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()));
    let greek = language.is_some_and(|l| l.starts_with("el"));
    // The Trash's folders, made at once: Files watches only those that exist
    // when it opens, so on a new account it missed what this service moved.
    for sub in ["files", "info"] {
        use std::os::unix::fs::DirBuilderExt;
        if let Err(e) = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(paths.trash.join(sub)) {
            tracing::warn!(error = %e, "could not make the Trash's folders");
        }
    }
    loop {
        match appdata::check(&paths, &mut PermissionsFile, greek) {
            Ok(r) => {
                for name in &r.trashed {
                    tracing::info!(app = %name, "moved its data to the Trash");
                }
                for name in &r.restored {
                    tracing::info!(app = %name, "brought its data back");
                }
            }
            Err(e) => tracing::error!(error = %format!("{e:#}"), "check failed"),
        }
        if cli.once {
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}
