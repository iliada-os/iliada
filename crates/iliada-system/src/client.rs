//! Talking to the system service (used by the `iliada` command and the apps).

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use iliada_types::lang::either;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

use crate::protocol::{Event, Request, Status};

/// Where the service listens (`ILIADA_SYSTEM_SOCKET` overrides it).
pub fn socket_path() -> PathBuf {
    std::env::var_os("ILIADA_SYSTEM_SOCKET").map(PathBuf::from).unwrap_or_else(|| crate::SOCKET.into())
}

/// How long a client waits for the service while it restarts (it does after
/// an update, to run the new version).
const RESTART_WAIT: Duration = Duration::from_secs(15);

/// Send `request`; `on_event` sees every progress event; returns the result.
pub async fn call(request: &Request, on_event: &mut (dyn FnMut(&Event) + Send)) -> Result<serde_json::Value> {
    // In a terminal (over SSH, say) there may be no password window: polkit
    // then asks here. It stays out of the way of a desktop's own window.
    let _agent = request.admin_action().and_then(|_| TerminalAgent::start());
    call_at(&socket_path(), request, on_event).await
}

async fn call_at(
    path: &Path,
    request: &Request,
    on_event: &mut (dyn FnMut(&Event) + Send),
) -> Result<serde_json::Value> {
    let deadline = Instant::now() + RESTART_WAIT;
    loop {
        match call_once(path, request, on_event, deadline).await? {
            Some(result) => return Ok(result),
            // Asking again only reads, so it is safe.
            None if repeatable(request) && Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            None => bail!(either(
                "the Iliada system service stopped before answering",
                "η υπηρεσία της Ιλιάδας σταμάτησε πριν απαντήσει"
            )),
        }
    }
}

/// Requests that change nothing, so they can be sent again.
fn repeatable(request: &Request) -> bool {
    matches!(request, Request::Status | Request::BackupList | Request::CheckSystemUpdate)
}

/// One connection; `None` when the service went away before answering.
async fn call_once(
    path: &Path,
    request: &Request,
    on_event: &mut (dyn FnMut(&Event) + Send),
    deadline: Instant,
) -> Result<Option<serde_json::Value>> {
    let stream = loop {
        match UnixStream::connect(path).await {
            Ok(s) => break s,
            // Not there yet, or not listening yet: it is (re)starting.
            Err(e)
                if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused)
                    && Instant::now() < deadline =>
            {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            Err(e) => {
                return Err(e)
                    .with_context(|| format!("the Iliada system service is not running ({})", path.display()));
            }
        }
    };
    let (read, mut write) = stream.into_split();
    let mut line = serde_json::to_string(request)?;
    line.push('\n');
    if write.write_all(line.as_bytes()).await.and(write.shutdown().await).is_err() {
        return Ok(None);
    }
    let mut lines = BufReader::new(read).lines();
    while let Ok(Some(l)) = lines.next_line().await {
        let event: Event = serde_json::from_str(&l).with_context(|| format!("bad reply from the service: {l}"))?;
        match event {
            Event::Done { result } => return Ok(Some(result)),
            Event::Failed { error } => bail!("{error}"),
            other => on_event(&other),
        }
    }
    Ok(None)
}

/// polkit's terminal password prompt for this process, while it lives.
struct TerminalAgent(std::process::Child);

impl TerminalAgent {
    fn start() -> Option<TerminalAgent> {
        use std::io::IsTerminal;
        if !std::io::stdin().is_terminal() {
            return None;
        }
        let bin = ["/run/current-system/sw/bin/pkttyagent", "/usr/bin/pkttyagent"]
            .into_iter()
            .find(|p| std::path::Path::new(p).exists())?;
        let child = std::process::Command::new(bin)
            .args(["--process", &std::process::id().to_string(), "--fallback"])
            .spawn()
            .ok()?;
        // It registers with polkit in a few milliseconds.
        std::thread::sleep(std::time::Duration::from_millis(300));
        Some(TerminalAgent(child))
    }
}

impl Drop for TerminalAgent {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// [`call`] and decode the result.
pub async fn call_as<T: DeserializeOwned>(request: &Request, on_event: &mut (dyn FnMut(&Event) + Send)) -> Result<T> {
    Ok(serde_json::from_value(call(request, on_event).await?)?)
}

pub async fn status() -> Result<Status> {
    call_as(&Request::Status, &mut |_| {}).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;
    use tokio::net::UnixListener;

    /// A service that is restarting: no socket at first, then one that
    /// closes the first connection without answering, then one that answers.
    #[tokio::test]
    async fn waits_for_a_restarting_service() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("socket");
        let server = {
            let path = path.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(600)).await;
                let listener = UnixListener::bind(&path).unwrap();
                let (mut first, _) = listener.accept().await.unwrap();
                let mut buf = Vec::new();
                let _ = first.read_to_end(&mut buf).await;
                drop(first);
                let (mut second, _) = listener.accept().await.unwrap();
                let _ = second.read_to_end(&mut buf).await;
                let done = serde_json::to_string(&Event::Done { result: serde_json::json!({ "ok": true }) }).unwrap();
                second.write_all(format!("{done}\n").as_bytes()).await.unwrap();
            })
        };
        let result = call_at(&path, &Request::Status, &mut |_| {}).await.unwrap();
        assert_eq!(result["ok"], true);
        server.await.unwrap();
    }
}
