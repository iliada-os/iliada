//! The phone link: finds phones on the network, keeps one connection per
//! device, pairs (with the person's confirmation and the pairing code), and
//! carries the clipboard both ways between paired devices.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use rustls::pki_types::CertificateDer;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::{Mutex, Semaphore, mpsc};

use crate::identity::Local;
use crate::packet::{
    CLIPBOARD, CLIPBOARD_CONNECT, Clipboard as ClipboardBody, ClipboardConnect, IDENTITY, Identity, PAIR, Packet, Pair,
    now_millis, now_secs, valid_device_id,
};
use crate::trust::{Paired, Trust};

/// How long a pairing request waits for an answer (as KDE Connect).
pub const PAIRING_WAIT: Duration = Duration::from_secs(30);
/// How far a pairing request's clock may be from ours (the protocol's).
pub const PAIRING_CLOCK_SKEW: u64 = 30 * 60;
/// How often this computer announces itself (also at start). Phones
/// announce themselves when their app opens or the network changes.
const ANNOUNCE_EVERY: Duration = Duration::from_secs(5 * 60);

/// Where the computer's clipboard is set (the phone's copies arrive here).
pub trait ClipboardSink: Send + Sync {
    fn set(&self, text: &str);
}

/// Called when a device asks to pair, with its name and the pairing code,
/// so the person hears of it even with Settings closed.
pub type OnPairRequest = Arc<dyn Fn(String, String) + Send + Sync>;

/// What can be changed, kept in `settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Share the clipboard with paired phones.
    pub clipboard: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { clipboard: true }
    }
}

impl std::fmt::Debug for Options {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Options").field("state_dir", &self.state_dir).field("discovery", &self.discovery).finish()
    }
}

pub struct Options {
    pub state_dir: PathBuf,
    /// Find devices with UDP announcements (off in tests).
    pub discovery: bool,
    pub tcp_ports: std::ops::RangeInclusive<u16>,
    pub clipboard: Arc<dyn ClipboardSink>,
    pub on_pair_request: Option<OnPairRequest>,
}

#[derive(Debug, Clone, PartialEq)]
enum Pairing {
    None,
    /// The device asked; the person has not answered yet.
    Incoming {
        timestamp: u64,
        since: Instant,
    },
    /// This computer asked; the device has not answered yet.
    Outgoing {
        timestamp: u64,
        since: Instant,
    },
}

struct Link {
    identity: Identity,
    cert: CertificateDer<'static>,
    tx: mpsc::Sender<Packet>,
    pairing: Pairing,
    /// Each connection gets a number, so an old one closing does not remove
    /// a newer one for the same device.
    serial: u64,
}

struct State {
    trust: Trust,
    links: HashMap<String, Link>,
    connecting: HashSet<String>,
    settings: Settings,
    /// The computer's latest clipboard text and when it was copied (ms).
    latest: Option<(String, u64)>,
    /// The last text a phone put in the clipboard, so it is not sent back.
    from_phone: Option<String>,
    next_serial: u64,
}

/// A device as Settings shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceStatus {
    pub id: String,
    pub name: String,
    pub device_type: Option<String>,
    pub paired: bool,
    pub connected: bool,
    /// The device asks to pair: show this code and Accept / Decline.
    pub asks_to_pair: Option<String>,
    /// This computer asked: the device shows this code too.
    pub waiting_for: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub name: String,
    pub clipboard: bool,
    pub devices: Vec<DeviceStatus>,
}

impl std::fmt::Debug for Daemon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Daemon").field("device_id", &self.local.device_id).field("tcp_port", &self.tcp_port()).finish()
    }
}

pub struct Daemon {
    local: Arc<Local>,
    options: Options,
    state: Mutex<State>,
    /// The TCP port this computer listens on (once listening).
    tcp_port: std::sync::OnceLock<u16>,
    handshakes: Arc<Semaphore>,
    /// The background tasks, stopped by `shutdown`.
    tasks: std::sync::Mutex<Vec<tokio::task::AbortHandle>>,
}

impl Daemon {
    pub fn new(local: Local, options: Options) -> Arc<Daemon> {
        let settings = std::fs::read(options.state_dir.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let state = State {
            trust: Trust::load(&options.state_dir),
            links: HashMap::new(),
            connecting: HashSet::new(),
            settings,
            latest: None,
            from_phone: None,
            next_serial: 0,
        };
        Arc::new(Daemon {
            local: Arc::new(local),
            options,
            state: Mutex::new(state),
            tcp_port: std::sync::OnceLock::new(),
            handshakes: Arc::new(Semaphore::new(16)),
            tasks: std::sync::Mutex::new(Vec::new()),
        })
    }

    /// Run `task` in the background until it ends or `shutdown`.
    fn spawn(&self, task: impl std::future::Future<Output = ()> + Send + 'static) {
        let handle = tokio::spawn(task);
        let mut tasks = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        tasks.retain(|t| !t.is_finished());
        tasks.push(handle.abort_handle());
    }

    /// Stop listening, close every connection and stop announcing.
    pub async fn shutdown(&self) {
        let tasks: Vec<_> = self.tasks.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect();
        for t in tasks {
            t.abort();
        }
        self.state.lock().await.links.clear();
    }

    pub fn device_id(&self) -> &str {
        &self.local.device_id
    }

    pub fn tcp_port(&self) -> Option<u16> {
        self.tcp_port.get().copied()
    }

    /// Listen for connections, and announce and discover over UDP. Returns
    /// once listening; the rest runs in the background.
    pub async fn start(self: &Arc<Daemon>) -> Result<()> {
        let listener = bind_tcp(self.options.tcp_ports.clone()).await?;
        let port = listener.local_addr()?.port();
        let _ = self.tcp_port.set(port);
        tracing::info!(port, "listening for phones");
        let me = Arc::clone(self);
        self.spawn(async move { me.accept_loop(listener).await });
        if self.options.discovery {
            let me = Arc::clone(self);
            self.spawn(async move {
                if let Err(e) = me.discovery_loop().await {
                    tracing::warn!("finding phones on the network stopped: {e:#}");
                }
            });
        }
        let me = Arc::clone(self);
        self.spawn(async move { me.expire_pairings().await });
        Ok(())
    }

    async fn accept_loop(self: Arc<Daemon>, listener: TcpListener) {
        loop {
            let Ok((tcp, from)) = listener.accept().await else { continue };
            let Ok(permit) = Arc::clone(&self.handshakes).try_acquire_owned() else {
                tracing::debug!(%from, "too many connections being set up; refused");
                continue;
            };
            let me = Arc::clone(&self);
            let local = Arc::clone(&self.local);
            // The trusted certificates, read before the handshake starts.
            let pins: HashMap<String, CertificateDer<'static>> = {
                let state = self.state.lock().await;
                state.trust.devices().iter().filter_map(|(id, p)| Some((id.clone(), p.cert()?))).collect()
            };
            tokio::spawn(async move {
                let result = crate::link::accept(&local, |id| pins.get(id).cloned(), tcp).await;
                drop(permit);
                match result {
                    Ok(est) => me.adopt(est).await,
                    Err(e) => tracing::debug!(%from, "connection not set up: {e:#}"),
                }
            });
        }
    }

    async fn discovery_loop(self: Arc<Daemon>) -> Result<()> {
        let socket = bind_udp()?;
        let me = Arc::clone(&self);
        let announce = Arc::clone(&socket);
        self.spawn(async move {
            loop {
                me.announce(&announce).await;
                tokio::time::sleep(ANNOUNCE_EVERY).await;
            }
        });
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            let (n, from) = socket.recv_from(&mut buf).await.context("listening for announcements")?;
            let Ok(packet) = Packet::parse(buf[..n].trim_ascii_end()) else { continue };
            if packet.kind != IDENTITY {
                continue;
            }
            let Ok(id) = packet.body::<Identity>() else { continue };
            let Some(port) = id.tcp_port.and_then(|p| u16::try_from(p).ok()) else { continue };
            if id.device_id == self.local.device_id || !valid_device_id(&id.device_id) {
                continue;
            }
            // Another person logged in on this computer has a phone link
            // too; it is not a device to pair with.
            if on_this_computer(from.ip()) {
                continue;
            }
            let me = Arc::clone(&self);
            tokio::spawn(async move {
                let _ = me.connect_to(SocketAddr::new(from.ip(), port), &id).await;
            });
        }
    }

    async fn announce(&self, socket: &UdpSocket) {
        let identity = self.local.identity(self.tcp_port(), None);
        let line = Packet::new(IDENTITY, identity).to_line();
        let to = SocketAddr::new(IpAddr::V4(Ipv4Addr::BROADCAST), crate::packet::UDP_PORT);
        if let Err(e) = socket.send_to(&line, to).await {
            tracing::debug!("announcement not sent: {e}");
        }
    }

    /// Connect to a device that announced itself at `addr` (or whose
    /// address was given), unless already connected.
    pub async fn connect_to(self: &Arc<Daemon>, addr: SocketAddr, announced: &Identity) -> Result<()> {
        let pinned = {
            let mut state = self.state.lock().await;
            if state.links.contains_key(&announced.device_id) || !state.connecting.insert(announced.device_id.clone()) {
                return Ok(());
            }
            state.trust.get(&announced.device_id).and_then(Paired::cert)
        };
        let result = crate::link::connect(&self.local, pinned, addr, announced).await;
        self.state.lock().await.connecting.remove(&announced.device_id);
        match result {
            Ok(est) => {
                self.adopt(est).await;
                Ok(())
            }
            Err(e) => {
                tracing::debug!(%addr, "could not connect: {e:#}");
                Err(e)
            }
        }
    }

    /// A connection is ready: keep it (unless the device already has one)
    /// and start reading and writing its packets.
    async fn adopt(self: &Arc<Daemon>, est: crate::link::Established) {
        let id = est.peer.device_id.clone();
        let (tx, mut rx) = mpsc::channel::<Packet>(64);
        let serial = {
            let mut state = self.state.lock().await;
            // A device that connects again (after a network change, or on
            // hearing an announcement) has given up its old connection: the
            // newest one wins, as in KDE Connect.
            if state.links.remove(&id).is_some() {
                tracing::debug!(device = %id, "connected again; the old connection is replaced");
            }
            state.next_serial += 1;
            let serial = state.next_serial;
            state.links.insert(
                id.clone(),
                Link { identity: est.peer.clone(), cert: est.cert.clone(), tx, pairing: Pairing::None, serial },
            );
            serial
        };
        tracing::info!(device = %est.peer.display_name(), "connected");
        let (read, mut write) = tokio::io::split(est.stream);
        self.spawn(async move {
            while let Some(p) = rx.recv().await {
                if write.write_all(&p.to_line()).await.is_err() || write.flush().await.is_err() {
                    break;
                }
            }
        });
        if self.is_paired(&id).await {
            self.on_paired(&id).await;
        }
        let me = Arc::clone(self);
        self.spawn(async move {
            let mut reader = BufReader::new(read);
            let (ptx, mut prx) = mpsc::unbounded_channel();
            let reading = crate::link::read_packets(&mut reader, move |p| {
                let _ = ptx.send(p);
            });
            let handling = async {
                while let Some(p) = prx.recv().await {
                    me.on_packet(&id, p).await;
                }
            };
            let (r, ()) = tokio::join!(reading, handling);
            if let Err(e) = r {
                tracing::debug!(device = %id, "connection ended: {e:#}");
            }
            let mut state = me.state.lock().await;
            if state.links.get(&id).is_some_and(|l| l.serial == serial) {
                state.links.remove(&id);
            }
            tracing::info!(device = %id, "disconnected");
        });
    }

    async fn is_paired(&self, id: &str) -> bool {
        let state = self.state.lock().await;
        is_paired(&state, id)
    }

    /// A device is now paired (or a paired device connected): give it the
    /// current clipboard.
    async fn on_paired(&self, id: &str) {
        let state = self.state.lock().await;
        if !state.settings.clipboard {
            return;
        }
        if let (Some((content, timestamp)), Some(link)) = (&state.latest, state.links.get(id)) {
            let body = ClipboardConnect { content: content.clone(), timestamp: *timestamp };
            let _ = link.tx.try_send(Packet::new(CLIPBOARD_CONNECT, body));
        }
    }

    async fn on_packet(&self, id: &str, packet: Packet) {
        if packet.kind == PAIR {
            match packet.body::<Pair>() {
                Ok(pair) => self.on_pair(id, pair).await,
                Err(e) => tracing::debug!("{e:#}"),
            }
            return;
        }
        // Everything else only from a paired device.
        if !self.is_paired(id).await {
            return;
        }
        match packet.kind.as_str() {
            CLIPBOARD => {
                if let Ok(c) = packet.body::<ClipboardBody>() {
                    self.put_in_clipboard(c.content, now_millis()).await;
                }
            }
            CLIPBOARD_CONNECT => {
                if let Ok(c) = packet.body::<ClipboardConnect>() {
                    // Older than what this computer has: ignored (protocol).
                    let newer = {
                        let state = self.state.lock().await;
                        c.timestamp > 0 && state.latest.as_ref().is_none_or(|(_, t)| c.timestamp > *t)
                    };
                    if newer {
                        self.put_in_clipboard(c.content, c.timestamp).await;
                    }
                }
            }
            _ => {}
        }
    }

    async fn put_in_clipboard(&self, content: String, timestamp: u64) {
        let mut state = self.state.lock().await;
        if !state.settings.clipboard || content.is_empty() {
            return;
        }
        state.from_phone = Some(content.clone());
        state.latest = Some((content.clone(), timestamp));
        drop(state);
        self.options.clipboard.set(&content);
    }

    async fn on_pair(&self, id: &str, pair: Pair) {
        let mut state = self.state.lock().await;
        let Some(pairing) = state.links.get(id).map(|l| l.pairing.clone()) else { return };
        let paired = is_paired(&state, id);
        let send = |state: &State, pair: bool| {
            if let Some(link) = state.links.get(id) {
                let _ = link.tx.try_send(Packet::new(PAIR, Pair { pair, timestamp: None }));
            }
        };
        match (pair.pair, pairing) {
            // The device accepted this computer's request.
            (true, Pairing::Outgoing { .. }) => {
                let link = state.links.get_mut(id).expect("present");
                link.pairing = Pairing::None;
                let record = paired_record(link);
                if let Err(e) = state.trust.pair(id, record) {
                    tracing::warn!("{e:#}");
                }
                drop(state);
                tracing::info!(device = %id, "paired");
                self.on_paired(id).await;
            }
            // Already paired: confirm, as KDE Connect does.
            (true, Pairing::None) if paired => send(&state, true),
            (true, Pairing::None) => {
                let Some(timestamp) = pair.timestamp else {
                    tracing::debug!(device = %id, "pairing request without a time; ignored");
                    return;
                };
                if now_secs().abs_diff(timestamp) > PAIRING_CLOCK_SKEW {
                    tracing::info!(device = %id, "pairing request with a clock far from this computer's; refused");
                    send(&state, false);
                    return;
                }
                let link = state.links.get_mut(id).expect("present");
                link.pairing = Pairing::Incoming { timestamp, since: Instant::now() };
                let name = link.identity.display_name();
                tracing::info!(device = %name, "asks to pair");
                let code = crate::tls::public_key(&link.cert)
                    .map(|peer| crate::tls::pairing_code(&self.local.public_key, &peer, timestamp));
                if let (Some(tell), Ok(code)) = (&self.options.on_pair_request, code) {
                    tell(name, code);
                }
            }
            (true, Pairing::Incoming { .. }) => {}
            // Refused, cancelled, or unpaired by the device.
            (false, _) => {
                if let Some(link) = state.links.get_mut(id) {
                    link.pairing = Pairing::None;
                }
                if paired {
                    if let Err(e) = state.trust.forget(id) {
                        tracing::warn!("{e:#}");
                    }
                    tracing::info!(device = %id, "unpaired by the device");
                }
            }
        }
    }

    async fn expire_pairings(self: Arc<Daemon>) {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let mut state = self.state.lock().await;
            for link in state.links.values_mut() {
                let since = match link.pairing {
                    Pairing::Incoming { since, .. } | Pairing::Outgoing { since, .. } => since,
                    Pairing::None => continue,
                };
                if since.elapsed() > PAIRING_WAIT {
                    link.pairing = Pairing::None;
                    let _ = link.tx.try_send(Packet::new(PAIR, Pair { pair: false, timestamp: None }));
                }
            }
        }
    }

    /// The person asks to pair with a connected device.
    pub async fn request_pair(&self, id: &str) -> Result<()> {
        let mut state = self.state.lock().await;
        if is_paired(&state, id) {
            return Ok(());
        }
        let link = state.links.get_mut(id).context("that device is not connected")?;
        let timestamp = now_secs();
        link.pairing = Pairing::Outgoing { timestamp, since: Instant::now() };
        link.tx.try_send(Packet::new(PAIR, Pair { pair: true, timestamp: Some(timestamp) })).ok();
        Ok(())
    }

    /// The person accepts a device's request.
    pub async fn accept(&self, id: &str) -> Result<()> {
        let mut state = self.state.lock().await;
        let link = state.links.get_mut(id).context("that device is not connected")?;
        if !matches!(link.pairing, Pairing::Incoming { .. }) {
            bail!("that device is not asking to pair");
        }
        link.pairing = Pairing::None;
        link.tx.try_send(Packet::new(PAIR, Pair { pair: true, timestamp: None })).ok();
        let record = paired_record(link);
        state.trust.pair(id, record)?;
        drop(state);
        tracing::info!(device = %id, "paired");
        self.on_paired(id).await;
        Ok(())
    }

    /// The person declines a request, or cancels their own.
    pub async fn decline(&self, id: &str) -> Result<()> {
        let mut state = self.state.lock().await;
        if let Some(link) = state.links.get_mut(id)
            && link.pairing != Pairing::None
        {
            link.pairing = Pairing::None;
            link.tx.try_send(Packet::new(PAIR, Pair { pair: false, timestamp: None })).ok();
        }
        Ok(())
    }

    /// The person removes a paired device.
    pub async fn unpair(&self, id: &str) -> Result<()> {
        let mut state = self.state.lock().await;
        if let Some(link) = state.links.get_mut(id) {
            link.pairing = Pairing::None;
            link.tx.try_send(Packet::new(PAIR, Pair { pair: false, timestamp: None })).ok();
        }
        state.trust.forget(id)
    }

    pub async fn set_clipboard_sharing(&self, on: bool) -> Result<()> {
        let mut state = self.state.lock().await;
        state.settings.clipboard = on;
        if !on {
            state.latest = None;
        }
        let json = serde_json::to_vec_pretty(&state.settings)?;
        crate::identity::write_private(&self.options.state_dir.join("settings.json"), &json)
    }

    /// The computer's clipboard changed (text only; secrets never get here).
    pub async fn copied_here(&self, content: String) {
        let mut state = self.state.lock().await;
        if !state.settings.clipboard || content.is_empty() {
            return;
        }
        // What a phone just put there comes back from the clipboard; it is
        // not sent back.
        if state.from_phone.as_deref() == Some(content.as_str()) {
            return;
        }
        state.latest = Some((content.clone(), now_millis()));
        let paired: Vec<mpsc::Sender<Packet>> =
            state.links.iter().filter(|(id, _)| is_paired(&state, id)).map(|(_, l)| l.tx.clone()).collect();
        drop(state);
        for tx in paired {
            let _ = tx.try_send(Packet::new(CLIPBOARD, ClipboardBody { content: content.clone() }));
        }
    }

    pub async fn status(&self) -> Status {
        let state = self.state.lock().await;
        let mut devices: Vec<DeviceStatus> = Vec::new();
        for (id, link) in &state.links {
            let code = |timestamp| {
                crate::tls::public_key(&link.cert)
                    .ok()
                    .map(|peer| crate::tls::pairing_code(&self.local.public_key, &peer, timestamp))
            };
            devices.push(DeviceStatus {
                id: id.clone(),
                name: link.identity.display_name(),
                device_type: link.identity.device_type.clone(),
                paired: is_paired(&state, id),
                connected: true,
                asks_to_pair: match link.pairing {
                    Pairing::Incoming { timestamp, .. } => code(timestamp),
                    _ => None,
                },
                waiting_for: match link.pairing {
                    Pairing::Outgoing { timestamp, .. } => code(timestamp),
                    _ => None,
                },
            });
        }
        for (id, p) in state.trust.devices() {
            if !state.links.contains_key(id) {
                devices.push(DeviceStatus {
                    id: id.clone(),
                    name: p.name.clone(),
                    device_type: p.device_type.clone(),
                    paired: true,
                    connected: false,
                    asks_to_pair: None,
                    waiting_for: None,
                });
            }
        }
        devices.sort_by(|a, b| (!a.paired, &a.name).cmp(&(!b.paired, &b.name)));
        Status { name: self.local.name.clone(), clipboard: state.settings.clipboard, devices }
    }
}

/// Paired: stored, and connected with the very certificate stored.
fn is_paired(state: &State, id: &str) -> bool {
    is_paired_link(&state.trust, id, &state.links)
}

fn is_paired_link(trust: &Trust, id: &str, links: &HashMap<String, Link>) -> bool {
    match (trust.get(id).and_then(Paired::cert), links.get(id)) {
        (Some(stored), Some(link)) => stored == link.cert,
        (Some(_), None) => true,
        _ => false,
    }
}

fn paired_record(link: &Link) -> Paired {
    Paired {
        name: link.identity.display_name(),
        device_type: link.identity.device_type.clone(),
        cert: hex::encode(link.cert.as_ref()),
    }
}

async fn bind_tcp(ports: std::ops::RangeInclusive<u16>) -> Result<TcpListener> {
    for port in ports.clone() {
        if let Ok(l) = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).await {
            return Ok(l);
        }
    }
    bail!("no free port in {}..={}", ports.start(), ports.end())
}

/// The UDP announcement port, shared (other programs may use it too).
/// Whether `ip` is one of this computer's own addresses: only a local
/// address can be bound to.
fn on_this_computer(ip: IpAddr) -> bool {
    ip.is_loopback() || std::net::UdpSocket::bind(SocketAddr::new(ip, 0)).is_ok()
}

fn bind_udp() -> Result<Arc<UdpSocket>> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    s.set_reuse_port(true)?;
    s.set_broadcast(true)?;
    s.set_nonblocking(true)?;
    s.bind(&SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), crate::packet::UDP_PORT).into())
        .context("the announcement port (UDP 1716)")?;
    Ok(Arc::new(UdpSocket::from_std(s.into())?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computers_addresses_are_told_apart() {
        assert!(on_this_computer(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        assert!(on_this_computer(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2))));
        // TEST-NET-1 (RFC 5737): never a local address.
        assert!(!on_this_computer(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1))));
    }
}
