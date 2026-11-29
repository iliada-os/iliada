//! This computer as phones see it: a device id, a name, a type, and its own
//! certificate, made once and kept in `~/.local/share/iliada/phone`.

use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

use crate::packet::{Identity, PROTOCOL_VERSION, sanitize_name, valid_device_id};
use crate::tls::OwnCert;

/// What this link can receive and send.
pub const CAPABILITIES: [&str; 2] = [crate::packet::CLIPBOARD, crate::packet::CLIPBOARD_CONNECT];

impl std::fmt::Debug for Local {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Local").field("device_id", &self.device_id).field("name", &self.name).finish_non_exhaustive()
    }
}

pub struct Local {
    pub device_id: String,
    pub name: String,
    pub device_type: &'static str,
    pub own: OwnCert,
    /// This computer's public key, for the pairing code.
    pub public_key: Vec<u8>,
}

impl Local {
    /// The identity packet: in plain text before encryption only the id, the
    /// version and the TCP port (or the device being connected to); the rest
    /// once encrypted.
    pub fn identity(&self, tcp_port: Option<u16>, target: Option<&Identity>) -> Identity {
        Identity {
            device_id: self.device_id.clone(),
            protocol_version: PROTOCOL_VERSION,
            device_name: Some(self.name.clone()),
            device_type: Some(self.device_type.to_owned()),
            incoming_capabilities: Some(CAPABILITIES.iter().map(|c| (*c).to_owned()).collect()),
            outgoing_capabilities: Some(CAPABILITIES.iter().map(|c| (*c).to_owned()).collect()),
            tcp_port: tcp_port.map(u32::from),
            target_device_id: target.map(|t| t.device_id.clone()),
            target_protocol_version: target.map(|t| t.protocol_version),
        }
    }
}

/// A newly made identity (used by `load_or_create` and tests).
impl std::fmt::Debug for Generated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Generated { .. }")
    }
}

pub struct Generated {
    pub cert: CertificateDer<'static>,
    pub key_pem: String,
    pub cert_pem: String,
    pub public_key: Vec<u8>,
}

/// A self-signed EC P-256 certificate whose common name is the device id,
/// valid from a year ago for ten years, as KDE Connect makes them.
pub fn generate(device_id: &str) -> Result<Generated> {
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).context("making a key")?;
    let mut params = rcgen::CertificateParams::default();
    let mut dn = rcgen::DistinguishedName::new();
    dn.push(rcgen::DnType::CommonName, device_id);
    dn.push(rcgen::DnType::OrganizationName, "KDE");
    dn.push(rcgen::DnType::OrganizationalUnitName, "KDE Connect");
    params.distinguished_name = dn;
    let now = std::time::SystemTime::now();
    params.not_before = (now - std::time::Duration::from_secs(365 * 24 * 3600)).into();
    params.not_after = (now + std::time::Duration::from_secs(10 * 365 * 24 * 3600)).into();
    let cert = params.self_signed(&key).context("making the certificate")?;
    Ok(Generated {
        cert: cert.der().clone(),
        key_pem: key.serialize_pem(),
        cert_pem: cert.pem(),
        public_key: key.public_key_der(),
    })
}

/// Where the phone link keeps its state.
pub fn state_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("iliada/phone")
}

/// Write `data` readable by this person only.
pub fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .with_context(|| format!("writing {}", tmp.display()))?;
    f.write_all(data)?;
    f.sync_all()?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// This computer's identity, made on first start.
pub fn load_or_create(dir: &Path) -> Result<Local> {
    fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    let (id_path, cert_path, key_path) = (dir.join("device-id"), dir.join("cert.pem"), dir.join("key.pem"));
    let existing = fs::read_to_string(&id_path).ok().map(|s| s.trim().to_owned()).filter(|s| valid_device_id(s));
    let (device_id, cert_pem, key_pem) = match (existing, fs::read(&cert_path), fs::read(&key_path)) {
        (Some(id), Ok(cert), Ok(key)) => (id, cert, key),
        _ => {
            let id = uuid::Uuid::new_v4().simple().to_string();
            let g = generate(&id)?;
            write_private(&key_path, g.key_pem.as_bytes())?;
            write_private(&cert_path, g.cert_pem.as_bytes())?;
            write_private(&id_path, id.as_bytes())?;
            (id, g.cert_pem.into_bytes(), g.key_pem.into_bytes())
        }
    };
    let cert = rustls::pki_types::pem::PemObject::from_pem_slice(&cert_pem).context("this computer's certificate")?;
    let key: PrivatePkcs8KeyDer<'static> =
        rustls::pki_types::pem::PemObject::from_pem_slice(&key_pem).context("this computer's key")?;
    let public_key = crate::tls::public_key(&cert)?;
    Ok(Local {
        device_id,
        name: computer_name(),
        device_type: if is_laptop() { "laptop" } else { "desktop" },
        own: OwnCert::new(cert, PrivateKeyDer::Pkcs8(key)),
        public_key,
    })
}

/// The computer's name as people set it (its host name), fit for phones.
pub fn computer_name() -> String {
    let raw = fs::read_to_string("/etc/hostname").unwrap_or_default();
    let name = sanitize_name(raw.trim());
    if name.is_empty() { "Iliada".to_owned() } else { name }
}

fn is_laptop() -> bool {
    fs::read_dir("/sys/class/power_supply")
        .map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().starts_with("BAT")))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_once_then_kept_and_private() {
        let dir = tempfile::tempdir().unwrap();
        let first = load_or_create(dir.path()).unwrap();
        let again = load_or_create(dir.path()).unwrap();
        assert_eq!(first.device_id, again.device_id);
        assert_eq!(first.public_key, again.public_key);
        assert!(valid_device_id(&first.device_id));
        let mode = fs::metadata(dir.path().join("key.pem")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let id = first.identity(Some(1716), None);
        assert_eq!(id.tcp_port, Some(1716));
        assert_eq!(id.device_name.as_deref(), Some(first.name.as_str()));
    }
}
