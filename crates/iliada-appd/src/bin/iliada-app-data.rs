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
