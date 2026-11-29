//! Settings talks to the phone link over a private socket
//! (`$XDG_RUNTIME_DIR/iliada-phone.sock`): one JSON request per line, one
//! JSON answer per line.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

use crate::daemon::{Daemon, Status};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Status,
    Pair { device: String },
    Accept { device: String },
    Decline { device: String },
    Unpair { device: String },
    Clipboard { on: bool },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Status(Status),
    Done,
    Error(String),
}

pub fn socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("iliada-phone.sock")
}

/// Answer requests on `path` until the program ends.
pub async fn serve(daemon: Arc<Daemon>, path: &Path) -> Result<()> {
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path).with_context(|| format!("listening on {}", path.display()))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    loop {
        let (stream, _) = listener.accept().await?;
        let daemon = Arc::clone(&daemon);
        tokio::spawn(async move {
            let (read, mut write) = stream.into_split();
            let mut lines = BufReader::new(read).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let answer = match serde_json::from_str::<Request>(&line) {
                    Ok(req) => handle(&daemon, req).await,
                    Err(e) => Answer::Error(format!("not a request: {e}")),
                };
                let mut out = serde_json::to_vec(&answer).unwrap_or_default();
                out.push(b'\n');
                if write.write_all(&out).await.is_err() {
                    break;
                }
            }
        });
    }
}

async fn handle(daemon: &Daemon, req: Request) -> Answer {
    let result = match req {
        Request::Status => return Answer::Status(daemon.status().await),
        Request::Pair { device } => daemon.request_pair(&device).await,
        Request::Accept { device } => daemon.accept(&device).await,
        Request::Decline { device } => daemon.decline(&device).await,
        Request::Unpair { device } => daemon.unpair(&device).await,
        Request::Clipboard { on } => daemon.set_clipboard_sharing(on).await,
    };
    match result {
        Ok(()) => Answer::Done,
        Err(e) => Answer::Error(format!("{e:#}")),
    }
}

/// Send one request (Settings and tests use this).
pub fn call(path: &Path, req: &Request) -> Result<Answer> {
    use std::io::{BufRead, Write};
    let mut stream = std::os::unix::net::UnixStream::connect(path).context("the phone link is not running")?;
    stream.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
    let mut line = serde_json::to_vec(req)?;
    line.push(b'\n');
    stream.write_all(&line)?;
    let mut answer = String::new();
    std::io::BufReader::new(stream).read_line(&mut answer)?;
    Ok(serde_json::from_str(&answer)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_read_as_settings_writes_them() {
        let r: Request = serde_json::from_str(r#"{"op":"pair","device":"abc"}"#).unwrap();
        assert_eq!(r, Request::Pair { device: "abc".into() });
        assert_eq!(serde_json::to_string(&Request::Status).unwrap(), r#"{"op":"status"}"#);
        assert_eq!(serde_json::to_string(&Answer::Done).unwrap(), r#""done""#);
    }
}
