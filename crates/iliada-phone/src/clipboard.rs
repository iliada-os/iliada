//! The computer's clipboard: phones' copies are put there with `wl-copy`,
//! and the computer's copies are seen with the data-control watcher shared
//! with clipboard history (iliada-search), so a copy a password manager
//! marks secret is never seen, let alone sent to a phone. Apps left out of
//! clipboard history (Settings, Privacy) are left out here too.

use std::io::Write;
use std::process::{Command, Stdio};

use iliada_search::clipboard::{Config, Store};

use crate::daemon::ClipboardSink;

/// Sets the clipboard with `wl-copy`.
#[derive(Debug)]
pub struct WlCopy;

impl ClipboardSink for WlCopy {
    fn set(&self, text: &str) {
        let child = Command::new("wl-copy")
            .args(["--type", "text/plain;charset=utf-8"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match child {
            Ok(mut child) => {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(text.as_bytes());
                }
                let _ = child.wait();
            }
            Err(e) => tracing::warn!("could not set the clipboard (wl-copy): {e}"),
        }
    }
}

/// The plain-text type to read from a copy, if it has one.
pub fn pick_text(mimes: &[String]) -> Option<String> {
    let base = |m: &str| m.split(';').next().unwrap_or(m).trim().to_ascii_lowercase();
    ["text/plain", "utf8_string", "text", "string"]
        .iter()
        .find_map(|want| mimes.iter().find(|m| base(m) == *want && !iliada_search::clipboard::mime_is_secret(m)))
        .cloned()
}

/// Watch the clipboard (on its own thread, again after the display goes
/// away), handing each text copy to `on_text`.
pub fn watch(on_text: impl Fn(String) + Send + Sync + 'static) {
    let on_text = std::sync::Arc::new(on_text);
    std::thread::spawn(move || {
        loop {
            let config_path = Store::default_paths().map(|(_, config)| config);
            let on_text = std::sync::Arc::clone(&on_text);
            let result = iliada_search::clipboard_watch::watch_with(pick_text, move |copy| {
                if let (Some(path), Some(app)) = (&config_path, &copy.source)
                    && Config::load(path).excludes(app)
                {
                    return;
                }
                if let Ok(text) = String::from_utf8(copy.data) {
                    on_text(text);
                }
            });
            if let Err(e) = result {
                tracing::debug!("clipboard not watched (trying again soon): {e:#}");
            }
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_plain_text_and_never_a_secret() {
        let m = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            pick_text(&m(&["image/png", "text/plain;charset=utf-8"])).as_deref(),
            Some("text/plain;charset=utf-8")
        );
        assert_eq!(pick_text(&m(&["UTF8_STRING"])).as_deref(), Some("UTF8_STRING"));
        assert_eq!(pick_text(&m(&["image/png"])), None);
    }
}
