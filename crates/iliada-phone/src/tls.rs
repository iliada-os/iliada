//! TLS between this computer and a phone, as KDE Connect does it: both
//! sides present self-signed certificates. A paired device must present the
//! very certificate stored when it was paired (pinning); an unpaired one is
//! accepted on first use, and the person confirms the pairing code.
//!
//! Unlike accepting any handshake, the signatures in the handshake are
//! verified: a device must hold the private key of the certificate it
//! presents, so a paired phone's certificate (which travels in the clear in
//! TLS 1.2) cannot be used by anyone else to pose as that phone.

use std::sync::Arc;

use anyhow::{Context, Result};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{DigitallySignedStruct, DistinguishedName, SignatureScheme};
use sha2::{Digest, Sha256};

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Checks the other device's certificate and handshake signatures.
#[derive(Debug)]
pub struct PeerVerifier {
    /// The certificate stored when the device was paired; `None` for a
    /// device not paired yet (any certificate, the person confirms).
    pinned: Option<CertificateDer<'static>>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl PeerVerifier {
    pub fn new(pinned: Option<CertificateDer<'static>>) -> Arc<PeerVerifier> {
        Arc::new(PeerVerifier { pinned, algorithms: provider().signature_verification_algorithms })
    }

    fn check(&self, presented: &CertificateDer<'_>) -> Result<(), rustls::Error> {
        // It must at least be a certificate we can read a key from.
        webpki::EndEntityCert::try_from(presented)
            .map_err(|_| rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding))?;
        match &self.pinned {
            Some(pinned) if pinned.as_ref() != presented.as_ref() => {
                Err(rustls::Error::InvalidCertificate(rustls::CertificateError::ApplicationVerificationFailure))
            }
            _ => Ok(()),
        }
    }
}

impl ServerCertVerifier for PeerVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        self.check(end_entity).map(|()| ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

impl ClientCertVerifier for PeerVerifier {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        self.check(end_entity).map(|()| ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

/// This computer's certificate and key, for both TLS roles.
/// Never prints the key.
impl std::fmt::Debug for OwnCert {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OwnCert { .. }")
    }
}

pub struct OwnCert {
    pub cert: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
}

impl OwnCert {
    pub fn new(cert: CertificateDer<'static>, key: PrivateKeyDer<'static>) -> OwnCert {
        OwnCert { cert, key }
    }

    /// The TLS server side (this computer opened the TCP connection).
    pub fn server_config(&self, verifier: Arc<PeerVerifier>) -> Result<rustls::ServerConfig> {
        rustls::ServerConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .context("TLS versions")?
            .with_client_cert_verifier(verifier)
            .with_single_cert(vec![self.cert.clone()], self.key.clone_key())
            .context("this computer's certificate")
    }

    /// The TLS client side (the other device opened the TCP connection).
    pub fn client_config(&self, verifier: Arc<PeerVerifier>) -> Result<rustls::ClientConfig> {
        rustls::ClientConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .context("TLS versions")?
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_client_auth_cert(vec![self.cert.clone()], self.key.clone_key())
            .context("this computer's certificate")
    }
}

/// A certificate's public key (SubjectPublicKeyInfo, DER).
pub fn public_key(cert: &CertificateDer<'_>) -> Result<Vec<u8>> {
    let parsed = webpki::EndEntityCert::try_from(cert).map_err(|e| anyhow::anyhow!("unreadable certificate: {e:?}"))?;
    Ok(parsed.subject_public_key_info().as_ref().to_vec())
}

/// The pairing code both devices show, as KDE Connect computes it: SHA-256
/// of both public keys (the larger first) and the pairing timestamp in
/// decimal, the first 8 hex digits in capitals.
pub fn pairing_code(own_key: &[u8], peer_key: &[u8], timestamp: u64) -> String {
    let (first, second) = if own_key < peer_key { (peer_key, own_key) } else { (own_key, peer_key) };
    let mut hash = Sha256::new();
    hash.update(first);
    hash.update(second);
    hash.update(timestamp.to_string().as_bytes());
    hex::encode_upper(hash.finalize())[..8].to_owned()
}

/// The name a TLS client gives the server; not checked by either side.
pub fn server_name() -> ServerName<'static> {
    ServerName::try_from("kdeconnect").expect("a valid name")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_code_is_symmetric_and_puts_the_larger_key_first() {
        let (a, b) = (b"aaaa".as_slice(), b"bbbb".as_slice());
        assert_eq!(pairing_code(a, b, 642247200), pairing_code(b, a, 642247200));
        let mut hash = Sha256::new();
        hash.update(b);
        hash.update(a);
        hash.update(b"642247200");
        assert_eq!(pairing_code(a, b, 642247200), hex::encode_upper(hash.finalize())[..8]);
        assert_ne!(pairing_code(a, b, 1), pairing_code(a, b, 2), "the timestamp counts");
    }

    #[test]
    fn a_pinned_certificate_must_match_exactly() {
        let one = crate::identity::generate("11111111111111111111111111111111").unwrap();
        let two = crate::identity::generate("22222222222222222222222222222222").unwrap();
        let v = PeerVerifier::new(Some(one.cert.clone()));
        assert!(v.check(&one.cert).is_ok());
        assert!(v.check(&two.cert).is_err());
        assert!(PeerVerifier::new(None).check(&two.cert).is_ok(), "not paired yet: on first use");
        assert!(PeerVerifier::new(None).check(&CertificateDer::from(vec![1, 2, 3])).is_err());
        assert_eq!(public_key(&one.cert).unwrap(), one.public_key);
    }
}
