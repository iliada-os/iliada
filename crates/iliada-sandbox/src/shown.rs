//! Whether an app that just ended ever showed a window.
//!
//! The launcher reads the compositor's list of windows
//! (ext-foreign-toplevel-list) while the app starts. An app closed by the
//! person a moment after it opened did open, whatever code it ends with:
//! Google Chrome ends with 1 when its terms are closed.

use std::collections::HashMap;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use wayland_client::backend::ObjectId;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, event_created_child};
use wayland_protocols::ext::foreign_toplevel_list::v1::client::ext_foreign_toplevel_handle_v1::{
    self, ExtForeignToplevelHandleV1,
};
use wayland_protocols::ext::foreign_toplevel_list::v1::client::ext_foreign_toplevel_list_v1::{
    self, ExtForeignToplevelListV1,
};

/// Set once the app has shown a window.
#[derive(Debug, Clone, Default)]
pub struct Shown(Arc<AtomicBool>);

impl Shown {
    pub fn any(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Watches, for at most about `time`, for a new window that goes by one of
/// `names`. Call it before the app starts. Without a list of windows the
/// answer stays no.
pub fn watch(display: &Path, names: Vec<String>, time: Duration) -> Shown {
    let shown = Shown::default();
    let (display, tell) = (display.to_owned(), shown.clone());
    std::thread::spawn(move || {
        if let Err(e) = follow(&display, names, time, &tell) {
            tracing::debug!("no list of windows: {e:#}");
        }
    });
    shown
}

/// The windows that came after the watch began.
struct New {
    names: Vec<String>,
    /// The windows listed first were open before the app was started.
    begun: bool,
    app_ids: HashMap<ObjectId, String>,
    found: bool,
}

impl New {
    /// A window without a name counts: Chrome's first one has none, and a
    /// needless "it closed" is worse than a missing one.
    fn is_ours(&self, app_id: &str) -> bool {
        app_id.is_empty() || self.names.iter().any(|n| n.eq_ignore_ascii_case(app_id))
    }
}

fn follow(display: &Path, names: Vec<String>, time: Duration, shown: &Shown) -> Result<()> {
    let started = Instant::now();
    let conn = Connection::from_socket(UnixStream::connect(display)?)?;
    let (globals, mut queue) = registry_queue_init::<New>(&conn)?;
    let _list: ExtForeignToplevelListV1 =
        globals.bind(&queue.handle(), 1..=1, ()).context("the display lists no windows")?;
    let mut new = New { names, begun: false, app_ids: HashMap::new(), found: false };
    queue.roundtrip(&mut new)?;
    new.begun = true;
    while !new.found && started.elapsed() < time {
        queue.blocking_dispatch(&mut new)?;
    }
    shown.0.store(new.found, Ordering::Relaxed);
    Ok(())
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for New {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtForeignToplevelListV1, ()> for New {
    fn event(
        new: &mut Self,
        _: &ExtForeignToplevelListV1,
        event: ext_foreign_toplevel_list_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_foreign_toplevel_list_v1::Event::Toplevel { toplevel } = event
            && new.begun
        {
            new.app_ids.insert(toplevel.id(), String::new());
        }
    }

    event_created_child!(New, ExtForeignToplevelListV1, [
        ext_foreign_toplevel_list_v1::EVT_TOPLEVEL_OPCODE => (ExtForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ExtForeignToplevelHandleV1, ()> for New {
    fn event(
        new: &mut Self,
        handle: &ExtForeignToplevelHandleV1,
        event: ext_foreign_toplevel_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_foreign_toplevel_handle_v1::Event;
        match event {
            Event::AppId { app_id } => {
                if let Some(known) = new.app_ids.get_mut(&handle.id()) {
                    *known = app_id;
                }
            }
            // Everything known about the window so far has been sent.
            Event::Done if new.app_ids.get(&handle.id()).is_some_and(|a| new.is_ours(a)) => new.found = true,
            Event::Closed => {
                new.app_ids.remove(&handle.id());
                handle.destroy();
            }
            _ => {}
        }
    }
}
