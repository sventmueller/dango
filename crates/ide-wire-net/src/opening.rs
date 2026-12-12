//! The frames before the conversation: a device proves its key, or pairs with a code.

use ring::hmac;
use ring::rand::{SecureRandom as _, SystemRandom};
use serde::{Deserialize, Serialize};
use spake2::{Ed25519Group, Identity, Password, Spake2};

use crate::Fingerprint;

/// The exporter label of a device's proof.
pub const PROOF_LABEL: &str = "EXPORTER-dango-device-proof";
/// The exporter label of a pairing.
pub const PAIRING_LABEL: &str = "EXPORTER-dango-pairing";
/// The digits of a pairing code.
pub const CODE_DIGITS: usize = 6;

/// A device's long-lived secret, which only it and the server know.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Key(pub [u8; 32]);

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(…)")
    }
}

impl Key {
    /// A new random key.
    pub fn new() -> std::io::Result<Key> {
        Ok(Key(random()?))
    }

    pub fn from_hex(text: &str) -> Option<Key> {
        crate::unhex(text)?.try_into().ok().map(Key)
    }

    pub fn to_hex(self) -> String {
        crate::hex(&self.0)
    }
}

/// What a paired client keeps to reach its server again: who it is, its key, and the certificate it pins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credentials {
    pub device: String,
    #[serde(with = "key_hex")]
    pub key: Key,
    #[serde(with = "fingerprint_hex")]
    pub fingerprint: Fingerprint,
}

/// What a successful pairing yields; the same as what the client keeps.
pub type Paired = Credentials;

/// What a client sends first, and after a challenge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "opening", rename_all = "snake_case")]
pub enum Opening {
    /// The device's id and the HMAC of the session's exporter under its key, in hexadecimal.
    Prove { device: String, proof: String },
    /// The device's name and its SPAKE2 message, in hexadecimal.
    Pair { name: String, message: String },
    /// The device's key confirmation, after the server's [`Answer::Challenge`].
    Confirm { confirmation: String },
}

/// What the server answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum Answer {
    /// The proof holds; `ide-wire` frames follow.
    Admitted,
    /// The server's SPAKE2 message and its key confirmation, in hexadecimal.
    Challenge { message: String, confirmation: String },
    /// The pairing succeeded; the connection ends after this.
    Paired(Credentials),
    /// Why the server refuses, in the user's words; the connection ends after this.
    Refused { reason: String },
}

impl Opening {
    pub fn to_body(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    pub fn from_body(body: &[u8]) -> Option<Opening> {
        serde_json::from_slice(body).ok()
    }
}

impl Answer {
    pub fn to_body(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    pub fn from_body(body: &[u8]) -> Option<Answer> {
        serde_json::from_slice(body).ok()
    }
}

/// The device's proof for the session whose exporter is `binding`.
pub fn proof(key: &Key, binding: &[u8; 32]) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, &key.0);
    crate::hex(hmac::sign(&key, &proof_message(binding)).as_ref())
}

/// Whether `proof` is the device's proof for this session, compared in constant time.
pub fn proof_holds(key: &Key, binding: &[u8; 32], proof: &str) -> bool {
    let Some(tag) = crate::unhex(proof) else { return false };
    hmac::verify(
        &hmac::Key::new(hmac::HMAC_SHA256, &key.0),
        &proof_message(binding),
        &tag,
    )
    .is_ok()
}

fn proof_message(binding: &[u8; 32]) -> Vec<u8> {
    let mut message = b"dango device proof 1\0".to_vec();
    message.extend_from_slice(binding);
    message
}

/// One side of a pairing in progress.
pub struct Pairing(Spake2<Ed25519Group>);

/// The SPAKE2 identities, with the session's exporter in the server's, so each TLS session pairs on its own and a
/// machine in the middle, which holds two sessions, gets mismatched keys on both.
fn identities(binding: &[u8; 32]) -> (Identity, Identity) {
    let server = format!("dango-server {}", crate::hex(binding));
    (Identity::new(server.as_bytes()), Identity::new(b"dango-device"))
}

impl Pairing {
    /// The device's side with the `code` the user typed, and its message.
    pub fn device(code: &str, binding: &[u8; 32]) -> (Pairing, String) {
        let (a, b) = identities(binding);
        let (state, message) = Spake2::<Ed25519Group>::start_b(&Password::new(normalize_code(code)), &a, &b);
        (Pairing(state), crate::hex(&message))
    }

    /// The server's side with the `code` it shows, and its message.
    pub fn server(code: &str, binding: &[u8; 32]) -> (Pairing, String) {
        let (a, b) = identities(binding);
        let (state, message) = Spake2::<Ed25519Group>::start_a(&Password::new(normalize_code(code)), &a, &b);
        (Pairing(state), crate::hex(&message))
    }

    /// The shared key from the other side's message, `None` for a malformed one; a wrong code yields a key that only
    /// the confirmations tell apart.
    pub fn finish(self, message: &str) -> Option<Shared> {
        let message = crate::unhex(message)?;
        self.0.finish(&message).ok().map(Shared)
    }
}

/// The key a pairing agreed on.
pub struct Shared(Vec<u8>);

impl Shared {
    /// The confirmation of `side`, which only a holder of the same code computes.
    pub fn confirmation(&self, side: Side) -> String {
        let key = hmac::Key::new(hmac::HMAC_SHA256, &self.0);
        crate::hex(hmac::sign(&key, side.label()).as_ref())
    }

    /// Whether `confirmation` is the other side's, compared in constant time.
    pub fn confirms(&self, side: Side, confirmation: &str) -> bool {
        let Some(tag) = crate::unhex(confirmation) else {
            return false;
        };
        hmac::verify(&hmac::Key::new(hmac::HMAC_SHA256, &self.0), side.label(), &tag).is_ok()
    }
}

/// Who confirms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Server,
    Device,
}

impl Side {
    fn label(self) -> &'static [u8] {
        match self {
            Side::Server => b"dango pairing server",
            Side::Device => b"dango pairing device",
        }
    }
}

/// The digits of a code as typed, whatever separates them.
pub fn normalize_code(code: &str) -> String {
    code.chars().filter(char::is_ascii_digit).collect()
}

/// A new pairing code, [`CODE_DIGITS`] random digits.
pub fn new_code() -> std::io::Result<String> {
    let mut code = String::with_capacity(CODE_DIGITS);
    while code.len() < CODE_DIGITS {
        let [byte] = random::<1>()?;
        // Bytes from 250 up are dropped so every digit is equally likely.
        if byte < 250 {
            code.push(char::from(b'0' + byte % 10));
        }
    }
    Ok(code)
}

/// A new device id.
pub fn new_device_id() -> std::io::Result<String> {
    Ok(crate::hex(&random::<16>()?))
}

fn random<const N: usize>() -> std::io::Result<[u8; N]> {
    let mut bytes = [0u8; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| std::io::Error::other("the system has no randomness"))?;
    Ok(bytes)
}

mod key_hex {
    use serde::{Deserialize as _, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(key: &super::Key, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&key.to_hex())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<super::Key, D::Error> {
        let text = String::deserialize(deserializer)?;
        super::Key::from_hex(&text).ok_or_else(|| serde::de::Error::custom("not a key"))
    }
}

mod fingerprint_hex {
    use serde::{Deserialize as _, Deserializer, Serializer};

    use crate::Fingerprint;

    pub(super) fn serialize<S: Serializer>(fingerprint: &Fingerprint, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&fingerprint.to_hex())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Fingerprint, D::Error> {
        let text = String::deserialize(deserializer)?;
        Fingerprint::from_hex(&text).ok_or_else(|| serde::de::Error::custom("not a fingerprint"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BINDING: [u8; 32] = [7; 32];

    fn pair(device_code: &str, server_code: &str, device_binding: [u8; 32]) -> bool {
        let (device, device_message) = Pairing::device(device_code, &device_binding);
        let (server, server_message) = Pairing::server(server_code, &BINDING);
        let server_key = server.finish(&device_message).unwrap();
        let device_key = device.finish(&server_message).unwrap();
        device_key.confirms(Side::Server, &server_key.confirmation(Side::Server))
            && server_key.confirms(Side::Device, &device_key.confirmation(Side::Device))
    }

    #[test]
    fn the_same_code_in_the_same_session_pairs() {
        assert!(pair("123 456", "123456", BINDING));
    }

    #[test]
    fn a_wrong_code_or_another_session_does_not() {
        assert!(!pair("123457", "123456", BINDING));
        assert!(!pair("123456", "123456", [8; 32]));
    }

    #[test]
    fn a_proof_holds_for_its_key_and_session_only() {
        let key = Key::new().unwrap();
        let proof = proof(&key, &BINDING);
        assert!(proof_holds(&key, &BINDING, &proof));
        assert!(!proof_holds(&key, &[8; 32], &proof));
        assert!(!proof_holds(&Key::new().unwrap(), &BINDING, &proof));
        assert!(!proof_holds(&key, &BINDING, "zz"));
    }

    #[test]
    fn codes_have_six_digits_and_credentials_read_back() {
        let code = new_code().unwrap();
        assert_eq!(code.len(), CODE_DIGITS);
        assert!(code.chars().all(|c| c.is_ascii_digit()));
        let credentials = Credentials {
            device: new_device_id().unwrap(),
            key: Key::new().unwrap(),
            fingerprint: Fingerprint([1; 32]),
        };
        let text = serde_json::to_string(&credentials).unwrap();
        assert_eq!(serde_json::from_str::<Credentials>(&text).unwrap(), credentials);
    }
}
