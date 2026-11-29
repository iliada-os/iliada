//! Iliada's phone link: copy on the phone, paste on the computer, and back,
//! with the free KDE Connect apps for Android and iPhone (the KDE Connect
//! protocol, version 8, over the local network).
//!
//! The connection layer is Iliada's own, written from the protocol
//! specification: handshake signatures are verified, a paired device must
//! present the certificate stored when it was paired, pairing shows a code
//! on both devices, and every line read is bounded.

pub mod clipboard;
pub mod control;
pub mod daemon;
pub mod identity;
pub mod link;
pub mod packet;
pub mod tls;
pub mod trust;
