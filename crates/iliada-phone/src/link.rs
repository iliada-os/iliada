//! One connection with another device, set up as the protocol says: the
//! device that heard the other's announcement opens a TCP connection and
//! says who it is (in plain text), then the connection is encrypted with the
//! opener as the TLS server, and both say who they are again, encrypted.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use rustls::pki_types::CertificateDer;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::{TlsAcceptor, TlsConnector, TlsStream};

use crate::identity::Local;
use crate::packet::{IDENTITY, Identity, MAX_LINE, MAX_PLAIN_LINE, Packet, valid_device_id};
use crate::tls::{PeerVerifier, server_name};

/// How long each step of setting up a connection may take.
pub const STEP: Duration = Duration::from_secs(10);

/// A connection ready for packets.
impl std::fmt::Debug for Established {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Established").field("peer", &self.peer).finish_non_exhaustive()
    }
}

pub struct Established {
    pub peer: Identity,
    pub cert: CertificateDer<'static>,
    pub stream: TlsStream<TcpStream>,
}

/// Read one line (without its newline) of at most `max` bytes. `None` at the
/// end of the stream. A longer line is an error, never a growing buffer.
pub async fn read_line<R: AsyncBufRead + Unpin>(r: &mut R, max: usize) -> Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    loop {
        let available = r.fill_buf().await.context("reading from the device")?;
        if available.is_empty() {
            return if line.is_empty() { Ok(None) } else { bail!("the connection closed in the middle of a packet") };
        }
        match available.iter().position(|b| *b == b'\n') {
            Some(end) => {
                line.extend_from_slice(&available[..end]);
                r.consume(end + 1);
                ensure!(line.len() <= max, "a packet longer than {max} bytes");
                return Ok(Some(line));
            }
            None => {
                let n = available.len();
                line.extend_from_slice(available);
                r.consume(n);
                ensure!(line.len() <= max, "a packet longer than {max} bytes");
            }
        }
    }
}

/// Read the plain identity line one byte at a time, so nothing after it
/// (the start of TLS) is taken from the socket.
async fn read_plain_identity(tcp: &mut TcpStream) -> Result<Identity> {
    let mut line = Vec::new();
    loop {
        let b = tcp.read_u8().await.context("reading the device's identity")?;
        if b == b'\n' {
            break;
        }
        line.push(b);
        ensure!(line.len() <= MAX_PLAIN_LINE, "an identity longer than {MAX_PLAIN_LINE} bytes");
    }
    let packet = Packet::parse(&line)?;
    ensure!(packet.kind == IDENTITY, "expected an identity, got {}", packet.kind);
    let id: Identity = packet.body()?;
    ensure!(valid_device_id(&id.device_id), "not a valid device id: {:?}", id.device_id);
    Ok(id)
}

/// The device's identity inside TLS; it must match what it said before.
async fn exchange_identities(
    local: &Local,
    plain: &Identity,
    stream: TlsStream<TcpStream>,
) -> Result<(Identity, TlsStream<TcpStream>)> {
    let mut stream = BufReader::new(stream);
    stream.get_mut().write_all(&Packet::new(IDENTITY, local.identity(None, None)).to_line()).await?;
    stream.get_mut().flush().await?;
    let line = timeout(STEP, read_line(&mut stream, MAX_PLAIN_LINE))
        .await
        .context("the device did not say who it is")??
        .context("the device closed the connection")?;
    let packet = Packet::parse(&line)?;
    ensure!(packet.kind == IDENTITY, "expected an identity, got {}", packet.kind);
    let peer: Identity = packet.body()?;
    ensure!(peer.device_id == plain.device_id, "the device changed its id during the handshake");
    ensure!(peer.protocol_version == plain.protocol_version, "the device changed its protocol version");
    ensure!(stream.buffer().is_empty(), "the device sent packets before its identity");
    Ok((peer, stream.into_inner()))
}

fn peer_cert(stream: &TlsStream<TcpStream>) -> Result<CertificateDer<'static>> {
    let (_, conn) = stream.get_ref();
    conn.peer_certificates().and_then(|c| c.first()).map(|c| c.clone().into_owned()).context("no certificate")
}

/// This computer heard `announced` (over UDP, or was given its address):
/// open the connection, say who we are, then encrypt as the TLS server.
pub async fn connect(
    local: &Local,
    pinned: Option<CertificateDer<'static>>,
    addr: SocketAddr,
    announced: &Identity,
) -> Result<Established> {
    let mut tcp =
        timeout(STEP, TcpStream::connect(addr)).await.context("connecting took too long")?.context("connecting")?;
    let _ = tcp.set_nodelay(true);
    let hello = Packet::new(IDENTITY, local.identity(None, Some(announced)));
    tcp.write_all(&hello.to_line()).await?;
    let acceptor = TlsAcceptor::from(Arc::new(local.own.server_config(PeerVerifier::new(pinned))?));
    let tls = timeout(STEP, acceptor.accept(tcp)).await.context("encrypting took too long")?.context("encrypting")?;
    let (peer, stream) = exchange_identities(local, announced, TlsStream::Server(tls)).await?;
    let cert = peer_cert(&stream)?;
    Ok(Established { peer, cert, stream })
}

/// Another device opened a connection to this computer: read who it is,
/// then encrypt as the TLS client. `pinned` gives the stored certificate of
/// a device by its id.
pub async fn accept(
    local: &Local,
    pinned: impl Fn(&str) -> Option<CertificateDer<'static>>,
    mut tcp: TcpStream,
) -> Result<Established> {
    let _ = tcp.set_nodelay(true);
    let plain = timeout(STEP, read_plain_identity(&mut tcp)).await.context("the device did not say who it is")??;
    ensure!(plain.device_id != local.device_id, "a connection from this computer itself");
    if let Some(target) = &plain.target_device_id {
        ensure!(target == &local.device_id, "the device was looking for another device");
    }
    let connector = TlsConnector::from(Arc::new(local.own.client_config(PeerVerifier::new(pinned(&plain.device_id)))?));
    let tls = timeout(STEP, connector.connect(server_name(), tcp))
        .await
        .context("encrypting took too long")?
        .context("encrypting")?;
    let (peer, stream) = exchange_identities(local, &plain, TlsStream::Client(tls)).await?;
    let cert = peer_cert(&stream)?;
    Ok(Established { peer, cert, stream })
}

/// Read packets until the connection ends.
pub async fn read_packets<R: AsyncBufRead + Unpin>(reader: &mut R, mut on_packet: impl FnMut(Packet)) -> Result<()> {
    while let Some(line) = read_line(reader, MAX_LINE).await? {
        if line.iter().all(|b| b.is_ascii_whitespace()) {
            continue;
        }
        match Packet::parse(&line) {
            Ok(p) => on_packet(p),
            Err(e) => tracing::debug!("ignored a packet: {e:#}"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lines_are_bounded_and_split_reads_are_kept() {
        let data: &[u8] = b"first\nsec";
        let mut r = BufReader::with_capacity(4, data.chain(&b"ond\n"[..]));
        assert_eq!(read_line(&mut r, 100).await.unwrap().unwrap(), b"first");
        assert_eq!(read_line(&mut r, 100).await.unwrap().unwrap(), b"second", "a packet split across reads");
        assert!(read_line(&mut r, 100).await.unwrap().is_none());
        let long = [b'x'; 50];
        let mut r = BufReader::with_capacity(8, &long[..]);
        assert!(read_line(&mut r, 10).await.is_err(), "too long");
        let mut r = BufReader::new(&b"cut"[..]);
        assert!(read_line(&mut r, 10).await.is_err(), "closed mid-packet");
    }
}
