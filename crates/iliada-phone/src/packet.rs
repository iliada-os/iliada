//! KDE Connect packets: one JSON object per line. Only the few this link
//! uses are typed here, from the protocol specification
//! (invent.kde.org/network/kdeconnect-meta, protocol.md); anything else is
//! received as a generic packet and ignored.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The protocol version spoken (KDE Connect's current one).
pub const PROTOCOL_VERSION: u32 = 8;
/// UDP port where devices announce themselves.
pub const UDP_PORT: u16 = 1716;
/// TCP ports a device may listen on, the first free one.
pub const TCP_PORTS: std::ops::RangeInclusive<u16> = 1716..=1764;

pub const IDENTITY: &str = "kdeconnect.identity";
pub const PAIR: &str = "kdeconnect.pair";
pub const CLIPBOARD: &str = "kdeconnect.clipboard";
pub const CLIPBOARD_CONNECT: &str = "kdeconnect.clipboard.connect";

/// The longest line read before encryption (an identity packet).
pub const MAX_PLAIN_LINE: usize = 16 * 1024;
/// The longest line read once encrypted (a large clipboard text).
pub const MAX_LINE: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Packet {
    /// Deprecated by the protocol, still sent (the time, in milliseconds).
    #[serde(default)]
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub body: Value,
}

impl Packet {
    pub fn new(kind: &str, body: impl Serialize) -> Packet {
        Packet { id: now_millis() as i64, kind: kind.to_owned(), body: serde_json::to_value(body).unwrap_or_default() }
    }

    /// The packet as it goes on the wire, with its newline.
    pub fn to_line(&self) -> Vec<u8> {
        let mut line = serde_json::to_vec(self).unwrap_or_default();
        line.push(b'\n');
        line
    }

    /// A packet from one received line (without its newline).
    pub fn parse(line: &[u8]) -> Result<Packet> {
        let p: Packet = serde_json::from_slice(line).context("not a KDE Connect packet")?;
        if !p.kind.starts_with("kdeconnect.") {
            bail!("not a KDE Connect packet type: {}", p.kind);
        }
        Ok(p)
    }

    /// The body as one of the typed packets below.
    pub fn body<T: for<'de> Deserialize<'de>>(&self) -> Result<T> {
        serde_json::from_value(self.body.clone()).with_context(|| format!("a {} packet with a bad body", self.kind))
    }
}

/// `kdeconnect.identity`: who a device is and what it can do.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub device_id: String,
    #[serde(deserialize_with = "number")]
    pub protocol_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incoming_capabilities: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outgoing_capabilities: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional_number")]
    pub tcp_port: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional_number")]
    pub target_protocol_version: Option<u32>,
}

impl Identity {
    /// A name fit to show: the protocol's forbidden marks removed, at most
    /// 32 characters, or the device id when nothing is left.
    pub fn display_name(&self) -> String {
        let name = self.device_name.as_deref().map(sanitize_name).unwrap_or_default();
        if name.is_empty() { self.device_id.clone() } else { name }
    }
}

/// Whether `id` is a device id the protocol allows.
pub fn valid_device_id(id: &str) -> bool {
    (32..=38).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A device name as the protocol allows it: no `"',;:.!?()[]<>`, 1 to 32
/// characters.
pub fn sanitize_name(name: &str) -> String {
    name.chars()
        .filter(|c| !"\"',;:.!?()[]<>".contains(*c) && !c.is_control())
        .take(32)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// `kdeconnect.pair`: a request (`pair` true, with a timestamp), an
/// acceptance (`pair` true), a refusal or an unpairing (`pair` false).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pair {
    pub pair: bool,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional_number")]
    pub timestamp: Option<u64>,
}

/// `kdeconnect.clipboard`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clipboard {
    pub content: String,
}

/// `kdeconnect.clipboard.connect`: the clipboard when a device connects,
/// with the time (ms) it was copied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipboardConnect {
    pub content: String,
    #[serde(deserialize_with = "number")]
    pub timestamp: u64,
}

pub fn now_millis() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn now_secs() -> u64 {
    now_millis() / 1000
}

/// Numbers may arrive as numbers or as strings (older implementations).
fn number<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: std::str::FromStr + TryFrom<u64>,
{
    match Value::deserialize(d)? {
        Value::Number(n) => {
            n.as_u64().and_then(|n| T::try_from(n).ok()).ok_or_else(|| serde::de::Error::custom("number out of range"))
        }
        Value::String(s) => s.trim().parse().map_err(|_| serde::de::Error::custom("not a number")),
        _ => Err(serde::de::Error::custom("not a number")),
    }
}

fn optional_number<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: std::str::FromStr + TryFrom<u64>,
{
    match Option::<Value>::deserialize(d)? {
        None | Some(Value::Null) => Ok(None),
        Some(v) => number(v).map(Some).map_err(serde::de::Error::custom),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_round_trip_and_numbers_as_strings() {
        let line = br#"{"id":0,"type":"kdeconnect.identity","body":{"deviceId":"740bd4b9b4184ee497d6caf1da8151be","protocolVersion":"8","deviceName":"FOSS Phone!","deviceType":"phone","tcpPort":1716}}"#;
        let p = Packet::parse(line).unwrap();
        assert_eq!(p.kind, IDENTITY);
        let id: Identity = p.body().unwrap();
        assert_eq!(id.protocol_version, 8);
        assert_eq!(id.tcp_port, Some(1716));
        assert_eq!(id.display_name(), "FOSS Phone");
        assert!(valid_device_id(&id.device_id));
        let again = Packet::parse(&Packet::new(IDENTITY, &id).to_line()[..]).unwrap();
        assert_eq!(again.body::<Identity>().unwrap(), id);
    }

    #[test]
    fn pair_and_clipboard_bodies() {
        let p =
            Packet::parse(br#"{"id":1,"type":"kdeconnect.pair","body":{"pair":true,"timestamp":642247200}}"#).unwrap();
        assert_eq!(p.body::<Pair>().unwrap(), Pair { pair: true, timestamp: Some(642247200) });
        let c = Packet::parse(br#"{"type":"kdeconnect.clipboard.connect","body":{"content":"hi","timestamp":"5"}}"#)
            .unwrap();
        assert_eq!(c.body::<ClipboardConnect>().unwrap(), ClipboardConnect { content: "hi".into(), timestamp: 5 });
    }

    #[test]
    fn rejects_what_is_not_a_packet() {
        assert!(Packet::parse(b"\xff\xfe").is_err(), "invalid UTF-8 is an error, never a panic");
        assert!(Packet::parse(br#"{"type":"other.thing","body":{}}"#).is_err());
        assert!(!valid_device_id("short"));
        assert!(!valid_device_id("740bd4b9b4184ee497d6caf1da8151be/../x"));
        assert_eq!(sanitize_name("\u{7}Ana's <phone>"), "Anas phone");
    }
}
