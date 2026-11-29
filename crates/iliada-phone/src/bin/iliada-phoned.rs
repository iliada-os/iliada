//! iliada-phoned: the phone link, one per person (their clipboard).
//!
//!   iliada-phoned          run (systemd user service)
//!
//! A device asking to pair shows a notification; its button opens
//! Settings → Phone, where the person compares the code and accepts.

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
        Options {
            state_dir,
            discovery: true,
            tcp_ports: packet::TCP_PORTS,
            clipboard: Arc::new(clipboard::WlCopy),
            on_pair_request: Some(Arc::new(notify_pair_request)),
        },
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

/// "Pixel wants to pair": a notification whose button opens Settings → Phone.
fn notify_pair_request(name: String, code: String) {
    let greek = std::env::var("LANG").is_ok_and(|l| l.starts_with("el"));
    let (button, title, body) = if greek {
        (
            "Άνοιγμα Ρυθμίσεων",
            format!("Η συσκευή {name} ζητά σύζευξη"),
            format!("Δείτε ότι δείχνει τον κωδικό {code} και αποδεχτείτε στις Ρυθμίσεις."),
        )
    } else {
        (
            "Open Settings",
            format!("{name} wants to pair"),
            format!("Check that it shows the code {code}, then accept in Settings."),
        )
    };
    std::thread::spawn(move || {
        let shown = std::process::Command::new("notify-send")
            .args(["--app-name=Settings", "--icon=phone-symbolic", "--expire-time=30000", "--wait"])
            .arg(format!("--action=open={button}"))
            .arg(title)
            .arg(body)
            .output();
        match shown {
            Ok(out) if String::from_utf8_lossy(&out.stdout).trim() == "open" => {
                let _ = std::process::Command::new("cosmic-settings").args(["iliada", "phone"]).spawn();
            }
            Ok(_) => {}
            Err(e) => tracing::warn!("could not show the pairing request: {e}"),
        }
    });
}
