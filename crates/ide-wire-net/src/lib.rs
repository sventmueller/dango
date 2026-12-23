//! The network leg of Dango's server protocol (docs/phase-22.md, E292, E293): a server that a device reaches over the
//! tailnet or an ssh tunnel speaks TLS 1.3 with a certificate of its own, which the device pins at pairing; the
//! device's first frame proves its key, bound to this very TLS session, before a single `ide-wire` message passes.
//!
//! Pairing needs a short code the server shows. The code never crosses the wire: both sides run CPace with it, bound
//! to the TLS session as well, so a machine in the middle neither learns it nor gets a key, and every wrong guess
//! costs one of a few attempts.
//!
//! After [`dial::open`] or [`admit::admit`] the conversation goes on unencrypted over one end of a Unix socket pair,
//! which [`pump`] joins to the TLS connection, so the code above the socket stays the same for every transport.
//!
//! A device proves an Ed25519 key pair whose private half never leaves it by what TLS 1.3 has for that, a client
//! certificate (docs/phase-32.md, E466): the server asks for one, takes any self-signed one whose holder signs the
//! handshake, and looks the SHA-256 of its SubjectPublicKeyInfo up in its list of devices. A device from before that
//! shows none and proves the key it shares with the server as before, and a server from before that never asks. A
//! machine in the middle can hide neither, since the pinned certificate signs the handshake the request is part of; a
//! pairing, which pins nothing yet, fails there, as its code is bound to the session.
//!
//! The crate knows nothing of `ide-core`, so the iPhone app builds it as well.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

#[cfg(any(feature = "server", test))]
pub mod admit;
#[cfg(any(feature = "server", test))]
mod deadline;
pub mod dial;
mod fingerprint;
mod frame;
pub mod keys;
pub mod opening;
mod pump;
mod shared_key;
mod tls;

pub use fingerprint::Fingerprint;
pub use frame::{read_frame, write_frame};
pub use keys::{DeviceKey, DeviceKeys, KeyPair, PublicKey, Secret};
pub use opening::Credentials;
pub use pump::pump;
pub use rustls;
pub use shared_key::Key;
pub use tls::{Pin, PinVerifier, exporter};
#[cfg(any(feature = "server", test))]
pub use tls::{ServerIdentity, server_config, write_private};

/// The port a server listens at unless its settings name another.
pub const DEFAULT_PORT: u16 = 7341;

/// The name in the server's certificate, the same for every server since the pin, not the name, tells them apart.
pub const SERVER_NAME: &str = "dango-server";

/// Lowercase hexadecimal.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

/// The bytes of hexadecimal `text`, `None` when it is none.
pub fn unhex(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_goes_both_ways() {
        assert_eq!(hex(&[0, 15, 255]), "000fff");
        assert_eq!(unhex("000fff"), Some(vec![0, 15, 255]));
        assert_eq!(unhex("0g"), None);
        assert_eq!(unhex("abc"), None);
    }
}
