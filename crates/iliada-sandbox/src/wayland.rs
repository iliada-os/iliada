//! A display socket that tells the compositor its clients are sandboxed.
//!
//! An app given the desktop's own Wayland socket looks, to COSMIC, like any
//! program the person started themselves: it could read the clipboard in
//! the background (data-control), capture the screen, draw over other
//! windows (layer-shell) or type into them (virtual keyboard). Instead,
//! each sandboxed app gets a socket of its own, made with the
//! `wp_security_context_v1` protocol: every connection to it carries the
//! sandbox engine, the app's id and an instance id, and COSMIC withholds
//! those privileged protocols from it. It is the mechanism Flatpak uses.
//!
//! The socket lives as long as the [`SecureDisplay`]: dropping it closes the
//! pipe the compositor watches, so the compositor stops accepting on it,
//! and removes the socket file.

use std::io::PipeWriter;
use std::os::fd::AsFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::wp::security_context::v1::client::wp_security_context_manager_v1::WpSecurityContextManagerV1;
use wayland_protocols::wp::security_context::v1::client::wp_security_context_v1::WpSecurityContextV1;

/// What COSMIC is told runs the app (anything but COSMIC's own panel
/// engine counts as sandboxed).
pub const SANDBOX_ENGINE: &str = "org.iliada-os.sandbox";

/// A sandboxed app's own display socket; see the module docs.
#[derive(Debug)]
pub struct SecureDisplay {
    path: PathBuf,
    // The compositor listens until this, the pipe's other end, is closed.
    _close: PipeWriter,
    _listener: UnixListener,
}

impl SecureDisplay {
    /// The socket to hand to the app (as its `wayland-0`).
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for SecureDisplay {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The socket's file name: the app id in safe characters, and this process.
fn socket_name(app_id: &str) -> String {
    let id: String =
        app_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
    format!("wayland-{id}-{}", std::process::id())
}

/// Remove display sockets left by an earlier run whose process is gone.
fn sweep_stale(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name();
        let Some(name) = name.to_str() else { continue };
        let Some(pid) = name.rsplit_once('-').and_then(|(_, p)| p.parse::<u32>().ok()) else { continue };
        if !name.starts_with("wayland-") {
            continue;
        }
        if !std::path::Path::new(&format!("/proc/{pid}")).exists() {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

struct State;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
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

impl Dispatch<WpSecurityContextManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &WpSecurityContextManagerV1,
        _: <WpSecurityContextManagerV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpSecurityContextV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &WpSecurityContextV1,
        _: <WpSecurityContextV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// Make a display socket in `dir` for `app_id`, through the compositor at
/// `host` (the desktop's own socket). Fails when the compositor does not
/// offer security contexts.
pub fn secure_display(host: &Path, dir: &Path, app_id: &str) -> Result<SecureDisplay> {
    let conn = Connection::from_socket(
        UnixStream::connect(host).with_context(|| format!("connecting to the display at {}", host.display()))?,
    )?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn).context("reading the display's globals")?;
    let qh = queue.handle();
    let manager: WpSecurityContextManagerV1 =
        globals.bind(&qh, 1..=1, ()).context("the display offers no security contexts (wp_security_context_v1)")?;

    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    sweep_stale(dir);
    let path = dir.join(socket_name(app_id));
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).with_context(|| format!("creating {}", path.display()))?;
    let (close_read, close_write) = std::io::pipe()?;

    let context = manager.create_listener(listener.as_fd(), close_read.as_fd(), &qh, ());
    context.set_sandbox_engine(SANDBOX_ENGINE.into());
    // The desktop entry id, so the compositor can name a window that does
    // not name itself (Chrome's first dialog has no app id): the dock then
    // shows the app's own icon instead of a blank one.
    context.set_app_id(iliada_bundle::desktop_entry_id(app_id));
    context.set_instance_id(std::process::id().to_string());
    context.commit();
    context.destroy();
    manager.destroy();
    // The compositor has its own copies of both descriptors once it has
    // read the requests.
    queue.roundtrip(&mut State).context("handing the socket to the display")?;
    drop(close_read);
    Ok(SecureDisplay { path, _close: close_write, _listener: listener })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_names_are_safe() {
        let n = socket_name("org.debian/../x y");
        assert!(n.starts_with("wayland-org.debian_.._x_y-"));
        assert!(!n.contains('/'));
    }

    #[test]
    fn stale_sockets_of_dead_processes_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let dead = dir.path().join("wayland-org.debian.google-chrome-stable-999999");
        let live = dir.path().join(format!("wayland-org.debian.google-chrome-stable-{}", std::process::id()));
        std::fs::write(&dead, "").unwrap();
        std::fs::write(&live, "").unwrap();
        sweep_stale(dir.path());
        assert!(!dead.exists(), "a socket whose process is gone is removed");
        assert!(live.exists(), "this process's socket stays");
    }

    #[test]
    fn no_display_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(secure_display(&dir.path().join("none"), dir.path(), "a.b").is_err());
    }
}
