//! iliada-phoned: the phone link, one per person (their clipboard).
//!
//!   iliada-phoned          run (systemd user service)

use std::sync::Arc;

use anyhow::Result;
use iliada_phone::daemon::{Daemon, Options};
use iliada_phone::{clipboard, control, identity, packet};

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let state_dir = identity::state_dir();
    let local = identity::load_or_create(&state_dir)?;
    tracing::info!(name = %local.name, id = %local.device_id, "phone link starting");
    let daemon = Daemon::new(
        local,
        Options { state_dir, discovery: true, tcp_ports: packet::TCP_PORTS, clipboard: Arc::new(clipboard::WlCopy) },
    );
    daemon.start().await?;
    let runtime = tokio::runtime::Handle::current();
    let d = Arc::clone(&daemon);
    clipboard::watch(move |text| {
        let d = Arc::clone(&d);
        runtime.spawn(async move { d.copied_here(text).await });
    });
    control::serve(daemon, &control::socket_path()).await
}
