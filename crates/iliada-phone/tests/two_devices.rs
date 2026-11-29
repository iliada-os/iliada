//! Two phone links on this machine: connect, pair (the same code on both),
//! share the clipboard both ways, refuse an impostor, unpair.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iliada_phone::daemon::{ClipboardSink, Daemon, DeviceStatus, Options};
use iliada_phone::identity;

#[derive(Default)]
struct FakeClipboard(Mutex<Vec<String>>);

impl ClipboardSink for FakeClipboard {
    fn set(&self, text: &str) {
        self.0.lock().unwrap().push(text.to_owned());
    }
}

impl FakeClipboard {
    fn last(&self) -> Option<String> {
        self.0.lock().unwrap().last().cloned()
    }
}

struct Device {
    daemon: Arc<Daemon>,
    clipboard: Arc<FakeClipboard>,
    _dir: tempfile::TempDir,
}

async fn device(ports: std::ops::RangeInclusive<u16>) -> Device {
    let dir = tempfile::tempdir().unwrap();
    let clipboard = Arc::new(FakeClipboard::default());
    let local = identity::load_or_create(dir.path()).unwrap();
    let daemon = Daemon::new(
        local,
        Options {
            state_dir: dir.path().to_owned(),
            discovery: false,
            tcp_ports: ports,
            clipboard: clipboard.clone(),
            on_pair_request: None,
        },
    );
    daemon.start().await.unwrap();
    Device { daemon, clipboard, _dir: dir }
}

async fn wait_for<F: Fn(&[DeviceStatus]) -> bool>(d: &Daemon, what: &str, ok: F) -> Vec<DeviceStatus> {
    for _ in 0..100 {
        let s = d.status().await;
        if ok(&s.devices) {
            return s.devices;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for {what}: {:?}", d.status().await);
}

async fn wait_clip(c: &FakeClipboard, want: &str) {
    for _ in 0..100 {
        if c.last().as_deref() == Some(want) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the clipboard never became {want:?} (it is {:?})", c.last());
}

/// `a` connects to `b` as if it heard `b`'s announcement.
async fn link(a: &Arc<Daemon>, b: &Arc<Daemon>) {
    try_link(a, b).await.unwrap();
}

async fn try_link(a: &Arc<Daemon>, b: &Arc<Daemon>) -> anyhow::Result<()> {
    let announced = iliada_phone::packet::Identity {
        device_id: b.device_id().to_owned(),
        protocol_version: iliada_phone::packet::PROTOCOL_VERSION,
        ..Default::default()
    };
    let addr = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), b.tcp_port().unwrap());
    a.connect_to(addr, &announced).await
}

#[tokio::test]
async fn pair_share_the_clipboard_refuse_an_impostor_and_unpair() {
    let a = device(42716..=42730).await;
    let b = device(42731..=42745).await;
    link(&a.daemon, &b.daemon).await;
    let a_id = a.daemon.device_id().to_owned();
    let b_id = b.daemon.device_id().to_owned();
    wait_for(&b.daemon, "the connection", |d| d.iter().any(|x| x.id == a_id && x.connected && !x.paired)).await;

    // Nothing but pairing goes between unpaired devices.
    a.daemon.copied_here("before pairing".into()).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(b.clipboard.last(), None);

    // Pair: both show the same code.
    a.daemon.request_pair(&b_id).await.unwrap();
    let asks = wait_for(&b.daemon, "the request", |d| d.iter().any(|x| x.asks_to_pair.is_some())).await;
    let code_b = asks.iter().find(|x| x.id == a_id).unwrap().asks_to_pair.clone().unwrap();
    let code_a = a.daemon.status().await.devices.into_iter().find(|x| x.id == b_id).unwrap().waiting_for.unwrap();
    assert_eq!(code_a, code_b);
    assert_eq!(code_a.len(), 8);
    b.daemon.accept(&a_id).await.unwrap();
    wait_for(&a.daemon, "pairing", |d| d.iter().any(|x| x.id == b_id && x.paired)).await;

    // The clipboard, both ways, without echoes.
    a.daemon.copied_here("from the computer".into()).await;
    wait_clip(&b.clipboard, "from the computer").await;
    b.daemon.copied_here("from the phone".into()).await;
    wait_clip(&a.clipboard, "from the phone").await;
    // A's clipboard watcher sees the phone's text arrive; it is not sent back.
    a.daemon.copied_here("from the phone".into()).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(b.clipboard.0.lock().unwrap().iter().filter(|t| *t == "from the phone").count(), 0);

    // Unpairing from either side ends it on both.
    b.daemon.unpair(&a_id).await.unwrap();
    wait_for(&a.daemon, "unpairing", |d| d.iter().any(|x| x.id == b_id && !x.paired)).await;
    a.daemon.copied_here("after unpairing".into()).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_ne!(b.clipboard.last().as_deref(), Some("after unpairing"));
}

#[tokio::test]
async fn an_impostor_cannot_reconnect_as_a_paired_device() {
    let a = device(43716..=43730).await;
    let b = device(43731..=43745).await;
    link(&a.daemon, &b.daemon).await;
    let (a_id, b_id) = (a.daemon.device_id().to_owned(), b.daemon.device_id().to_owned());
    wait_for(&b.daemon, "the connection", |d| d.iter().any(|x| x.id == a_id)).await;
    a.daemon.request_pair(&b_id).await.unwrap();
    wait_for(&b.daemon, "the request", |d| d.iter().any(|x| x.asks_to_pair.is_some())).await;
    b.daemon.accept(&a_id).await.unwrap();
    wait_for(&a.daemon, "pairing", |d| d.iter().any(|x| x.id == b_id && x.paired)).await;
    b.daemon.shutdown().await;
    drop(b);
    wait_for(&a.daemon, "the disconnection", |d| d.iter().any(|x| x.id == b_id && !x.connected)).await;

    // Same id as B, another key: the handshake fails (pinned certificate),
    // so A never lists it as connected.
    let fake_dir = tempfile::tempdir().unwrap();
    let mut fake = identity::load_or_create(fake_dir.path()).unwrap();
    fake.device_id = b_id.clone();
    let impostor = Daemon::new(
        fake,
        Options {
            state_dir: fake_dir.path().to_owned(),
            discovery: false,
            tcp_ports: 43746..=43760,
            clipboard: Arc::new(FakeClipboard::default()),
            on_pair_request: None,
        },
    );
    impostor.start().await.unwrap();
    // It calls A (A checks it as the TLS client), and A calls it (A checks
    // it as the TLS server): both fail.
    assert!(try_link(&impostor, &a.daemon).await.is_err());
    assert!(try_link(&a.daemon, &impostor).await.is_err());
    tokio::time::sleep(Duration::from_millis(300)).await;
    let s = a.daemon.status().await;
    let b_entry = s.devices.iter().find(|x| x.id == b_id).unwrap();
    assert!(b_entry.paired && !b_entry.connected, "the impostor was accepted: {s:?}");
}
