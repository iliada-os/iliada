//! Settings → Phone talks to the phone link (iliada-phoned) over its private
//! socket: one JSON request per line, one JSON answer per line. The types
//! mirror `iliada_phone::control`, read with serde_json only, so Settings
//! takes on none of the phone link's dependencies.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};

/// A device as the phone link describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// "phone", "tablet", "desktop", "laptop", "tv".
    pub kind: String,
    pub paired: bool,
    pub connected: bool,
    /// The device asks to pair: compare this code, then accept or decline.
    pub asks_to_pair: Option<String>,
    /// This computer asked: the device shows this code too.
    pub waiting_for: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Status {
    /// This computer's name, as phones list it.
    pub name: String,
    pub clipboard: bool,
    pub devices: Vec<Device>,
}

fn socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("iliada-phone.sock")
}

/// Send one request; the answer (`"done"`, `{"status":...}` or
/// `{"error":"..."}`).
fn call(request: Value) -> Result<Value, String> {
    let not_running = |_| crate::fl!("phone-not-running");
    let mut stream = UnixStream::connect(socket_path()).map_err(not_running)?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut line = request.to_string();
    line.push('\n');
    stream.write_all(line.as_bytes()).map_err(not_running)?;
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer).map_err(not_running)?;
    let answer: Value = serde_json::from_str(&answer).map_err(|e| e.to_string())?;
    match answer.get("error").and_then(Value::as_str) {
        Some(e) => Err(e.to_owned()),
        None => Ok(answer),
    }
}

fn parse_status(v: &Value) -> Option<Status> {
    let s = v.get("status")?;
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    let devices = s
        .get("devices")?
        .as_array()?
        .iter()
        .filter_map(|d| {
            Some(Device {
                id: text(d, "id")?,
                name: text(d, "name")?,
                kind: text(d, "device_type").unwrap_or_default(),
                paired: d.get("paired")?.as_bool()?,
                connected: d.get("connected")?.as_bool()?,
                asks_to_pair: text(d, "asks_to_pair"),
                waiting_for: text(d, "waiting_for"),
            })
        })
        .collect();
    Some(Status { name: text(s, "name")?, clipboard: s.get("clipboard")?.as_bool()?, devices })
}

pub async fn status() -> Result<Status, String> {
    blocking(|| call(json!({"op": "status"})).and_then(|v| parse_status(&v).ok_or_else(|| "bad answer".to_owned())))
        .await
}

/// What can be asked of the phone link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Pair(String),
    Accept(String),
    Decline(String),
    Unpair(String),
    Clipboard(bool),
}

pub async fn act(action: Action) -> Result<(), String> {
    let request = match action {
        Action::Pair(d) => json!({"op": "pair", "device": d}),
        Action::Accept(d) => json!({"op": "accept", "device": d}),
        Action::Decline(d) => json!({"op": "decline", "device": d}),
        Action::Unpair(d) => json!({"op": "unpair", "device": d}),
        Action::Clipboard(on) => json!({"op": "clipboard", "on": on}),
    };
    blocking(move || call(request).map(|_| ())).await
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

/// The icon for a kind of device.
pub fn icon(kind: &str) -> &'static str {
    match kind {
        "tablet" => "tablet-symbolic",
        "desktop" => "computer-symbolic",
        "laptop" => "laptop-symbolic",
        "tv" => "video-display-symbolic",
        _ => "phone-symbolic",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_status_the_phone_link_sends() {
        let v: Value = serde_json::from_str(
            r#"{"status":{"name":"desk","clipboard":true,"devices":[
                {"id":"a","name":"Pixel","device_type":"phone","paired":false,"connected":true,"asks_to_pair":"FADF094F","waiting_for":null},
                {"id":"b","name":"Tab","device_type":null,"paired":true,"connected":false,"asks_to_pair":null,"waiting_for":null}]}}"#,
        )
        .unwrap();
        let s = parse_status(&v).unwrap();
        assert_eq!(s.name, "desk");
        assert_eq!(s.devices.len(), 2);
        assert_eq!(s.devices[0].asks_to_pair.as_deref(), Some("FADF094F"));
        assert_eq!(s.devices[1].kind, "");
        assert!(s.devices[1].paired && !s.devices[1].connected);
    }
}
