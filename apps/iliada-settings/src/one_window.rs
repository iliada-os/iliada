//! One window for each of Iliada's apps and COSMIC Settings
//! (`iliada_system::one_window` decides; this asks over the session bus).

use std::collections::HashMap;
use std::fs::File;
use std::time::Duration;

use cosmic::dbus_activation::DbusActivationInterfaceProxyBlocking;
use iliada_system::one_window::{Turn, lock_path, take_turn};

/// Make this the one window of `app_id`: `Some`, held for as long as the app
/// runs, when this start should open it, and `None` when an open one came
/// forward (and did `action`, when there is one).
pub fn claim(app_id: &str, action: Option<&str>) -> Option<Option<File>> {
    // Up to two minutes for a first window that is slow to open.
    match take_turn(lock_path(app_id).as_deref(), Duration::from_millis(100), 1200, || come_forward(app_id, action)) {
        Turn::Open(lock) => Some(lock),
        Turn::HandedOver => {
            // Files gives what it opens no right to come forward, and the
            // open window then stayed behind it, with its question unseen.
            iliada_search::proto::focus_app(app_id);
            None
        }
    }
}

/// Ask the open window to come to the front. `false` while there is none on
/// the bus, or when it went away before it answered.
fn come_forward(app_id: &str, action: Option<&str>) -> bool {
    let Ok(conn) = zbus::blocking::Connection::session() else { return false };
    let path = format!("/{}", app_id.replace('.', "/"));
    let proxy = DbusActivationInterfaceProxyBlocking::builder(&conn)
        .destination(app_id.to_owned())
        .and_then(|b| b.path(path))
        .and_then(|b| b.build());
    let Ok(mut proxy) = proxy else { return false };
    let mut from = HashMap::new();
    for (name, var) in [("activation-token", "XDG_ACTIVATION_TOKEN"), ("desktop-startup-id", "DESKTOP_STARTUP_ID")] {
        if let Ok(value) = std::env::var(var) {
            from.insert(name, value.into());
        }
    }
    match action {
        Some(action) => proxy.activate_action(action, Vec::new(), from).is_ok(),
        None => proxy.activate(from).is_ok(),
    }
}
