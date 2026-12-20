//! The frames before the conversation: a device proves its key, or pairs with a code.

use pake_cpace::{CPace, ChannelIdentifier, NoAD, SESSION_ID_BYTES, SessionID, UnverifiedNegotiation};
use ring::hmac;
use ring::rand::{SecureRandom as _, SystemRandom};
use serde::{Deserialize, Serialize};

use crate::Fingerprint;
use crate::keys::{KeyPair, PublicKey, RENEWAL, Secret};

/// The exporter label of a device's proof.
pub const PROOF_LABEL: &str = "EXPORTER-dango-device-proof";
/// The exporter label of a pairing.
pub const PAIRING_LABEL: &str = "EXPORTER-dango-pairing";
pub const CODE_DIGITS: usize = 6;

/// Why the server admits no connection of a device it does not know, or whose proof does not hold.
pub(crate) const UNPAIRED: &str = "this device is not paired with the server";
/// Why a server without an open pairing code pairs nobody; like [`UNPAIRED`], a device tells it by these words.
pub(crate) const NO_CODE: &str = "the server has no pairing code open";

/// A device's long-lived secret, which only it and the server know; a server of protocol 6 replaces it by a
/// [`KeyPair`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Key(pub [u8; 32]);

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(…)")
    }
}

impl Key {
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
    pub key: Secret,
    #[serde(with = "fingerprint_hex")]
    pub fingerprint: Fingerprint,
    /// When the key pair was made, in seconds since 1970; 0 for a shared key.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub made: u64,
    /// The key pair that takes the place of `key`, kept from before the server hears of it until it was proven, so an
    /// interruption at any step leaves one the server knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<Next>,
}

/// A key pair on its way to take another key's place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Next {
    pub key: KeyPair,
    pub made: u64,
}

impl Credentials {
    /// Those of a device that shares `key` with the server.
    pub fn shared(device: String, key: Key, fingerprint: Fingerprint) -> Credentials {
        Credentials {
            device,
            key: Secret::Shared(key),
            fingerprint,
            made: 0,
            next: None,
        }
    }

    /// Those of a device registered with `pair`, which it made at `made`.
    pub fn of_pair(pair: KeyPair, made: u64, fingerprint: Fingerprint) -> Credentials {
        Credentials {
            device: pair.public().device_id(),
            key: Secret::Pair(pair),
            fingerprint,
            made,
            next: None,
        }
    }

    /// Whether the key is to be replaced at `now`: a shared one always, a pair once it is old.
    pub(crate) fn is_due(&self, now: u64) -> bool {
        let old = match self.key {
            Secret::Shared(_) => true,
            Secret::Pair(_) => now > self.made.saturating_add(RENEWAL.as_secs()),
        };
        old && self.next.is_none()
    }

    /// These once the server admitted the device by its next key.
    pub(crate) fn moved(&self) -> Option<Credentials> {
        let next = self.next.clone()?;
        Some(Credentials {
            key: Secret::Pair(next.key),
            made: next.made,
            next: None,
            ..self.clone()
        })
    }
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde hands the field by reference")]
fn is_zero(made: &u64) -> bool {
    *made == 0
}

/// What a client sends first, and after a challenge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "opening", rename_all = "snake_case")]
pub enum Opening {
    /// The device's id and the HMAC of the session's exporter under its key, in hexadecimal.
    Prove { device: String, proof: String },
    /// The device's name and its CPace message, in hexadecimal.
    Pair { name: String, message: String },
    /// The device's key confirmation, after the server's [`Answer::Challenge`].
    Confirm { confirmation: String },
    /// The device proved itself by the certificate it showed in the TLS handshake. `next` is to take the place of its
    /// key once the device shows that one.
    Connect {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next: Option<PublicKey>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum Answer {
    /// The proof holds; `ide-wire` frames follow.
    Admitted,
    /// The server's CPace message and its key confirmation, in hexadecimal.
    Challenge { message: String, confirmation: String },
    /// The pairing succeeded with the key of the certificate the device showed; the connection ends after this.
    Registered {
        device: String,
        #[serde(with = "fingerprint_hex")]
        fingerprint: Fingerprint,
    },
    /// [`Answer::Admitted`], and the key of the certificate the device showed took the place of its shared key.
    Enrolled,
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

/// Who pairs, by the names both sides put into what they compute.
const PARTIES: (&[u8], &[u8]) = (b"dango-device", b"dango-server");

/// One side of a pairing in progress: CPace over Ristretto255 with the code as its password (docs/phase-32.md, E489).
pub struct Pairing {
    state: CPace,
    side: Side,
}

#[derive(Clone, Copy)]
enum Side {
    Device,
    Server,
}

impl Pairing {
    /// The device's side with the `code` the user typed, and its message.
    pub fn device(code: &str, binding: &[u8; 32]) -> std::io::Result<(Pairing, String)> {
        Pairing::start(Side::Device, code, binding)
    }

    /// The server's side with the `code` it shows, and its message.
    pub fn server(code: &str, binding: &[u8; 32]) -> std::io::Result<(Pairing, String)> {
        Pairing::start(Side::Server, code, binding)
    }

    /// Takes the session's exporter `binding` in as well, so each TLS session pairs on its own and a machine in the
    /// middle, which holds two sessions, gets mismatched keys on both.
    fn start(side: Side, code: &str, binding: &[u8; 32]) -> std::io::Result<(Pairing, String)> {
        let mut session = SessionID::default();
        session.copy_from_slice(&binding[..SESSION_ID_BYTES]);
        let channel = ChannelIdentifier {
            id_a: PARTIES.0,
            id_b: PARTIES.1,
            extra_context: &[binding],
        };
        let state = CPace::new(&session, normalize_code(code).as_bytes(), &channel, &NoAD {})
            .map_err(|_| std::io::Error::other("the system has no randomness"))?;
        let message = crate::hex(state.message());
        Ok((Pairing { state, side }, message))
    }

    /// The shared key from the other side's message, `None` for a malformed one; a wrong code yields a key that only
    /// the confirmations tell apart.
    pub fn finish(self, message: &str) -> Option<Shared> {
        let theirs = crate::unhex(message)?;
        let agreed = match self.side {
            Side::Device => self.state.initiator_process_message::<NoAD>(theirs).ok()?.0,
            Side::Server => {
                let (theirs, _) = CPace::responder_process_message::<NoAD>(theirs).ok()?;
                theirs.finish(self.state).ok()?
            }
        };
        Some(Shared(agreed))
    }
}

/// The key a pairing agreed on, which counts once the other side confirmed it.
pub struct Shared(UnverifiedNegotiation);

impl Shared {
    /// This side's confirmation, which only a holder of the same code computes.
    pub fn confirmation(&self) -> String {
        crate::hex(&self.0.tag())
    }

    /// Whether `confirmation` is the other side's, compared in constant time.
    pub fn is_confirmed_by(self, confirmation: &str) -> bool {
        crate::unhex(confirmation).is_some_and(|tag| self.0.verify_tag(&tag).is_ok())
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

pub fn new_device_id() -> std::io::Result<String> {
    Ok(crate::hex(&random::<16>()?))
}

pub(crate) fn random<const N: usize>() -> std::io::Result<[u8; N]> {
    let mut bytes = [0u8; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| std::io::Error::other("the system has no randomness"))?;
    Ok(bytes)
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
        let (device, device_message) = Pairing::device(device_code, &device_binding).unwrap();
        let (server, server_message) = Pairing::server(server_code, &BINDING).unwrap();
        let server_key = server.finish(&device_message).unwrap();
        let device_key = device.finish(&server_message).unwrap();
        let (from_server, from_device) = (server_key.confirmation(), device_key.confirmation());
        let (device, server) = (
            device_key.is_confirmed_by(&from_server),
            server_key.is_confirmed_by(&from_device),
        );
        assert_eq!(device, server, "both sides agree on whether they paired");
        device
    }

    #[test]
    fn the_same_code_in_the_same_session_pairs() {
        assert!(pair("123 456", "123456", BINDING));
    }

    #[test]
    fn a_wrong_code_or_another_session_does_not() {
        assert!(!pair("123457", "123456", BINDING));
        assert!(!pair("123456", "123456", [8; 32]));
        let mut late = BINDING;
        late[31] = 8;
        assert!(!pair("123456", "123456", late), "every byte of the exporter counts");
    }

    #[test]
    fn a_message_sent_back_pairs_nobody_and_a_malformed_one_is_refused() {
        let start = || Pairing::server("123456", &BINDING).unwrap();
        let (server, own) = start();
        let shared = server.finish(&own).unwrap();
        let (_, other) = start();
        assert!(!shared.is_confirmed_by(&other));
        for message in ["", "zz", "00", &"00".repeat(32), &"ff".repeat(32), &"00".repeat(33)] {
            assert!(start().0.finish(message).is_none(), "{message}");
        }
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
        let shared = Credentials::shared(new_device_id().unwrap(), Key::new().unwrap(), Fingerprint([1; 32]));
        let mut moving = shared.clone();
        moving.next = Some(Next {
            key: KeyPair::new().unwrap(),
            made: 5,
        });
        for credentials in [&shared, &moving, &moving.moved().unwrap()] {
            let text = serde_json::to_string(credentials).unwrap();
            assert_eq!(serde_json::from_str::<Credentials>(&text).unwrap(), *credentials);
        }
        let Secret::Shared(key) = shared.key else {
            panic!("shared")
        };
        let as_before = serde_json::json!({
            "device": shared.device, "key": key.to_hex(), "fingerprint": shared.fingerprint.to_hex(),
        });
        assert_eq!(
            serde_json::to_value(&shared).unwrap(),
            as_before,
            "a client and a server from before key pairs read it"
        );
    }

    #[test]
    fn a_shared_key_is_replaced_at_once_and_a_pair_after_ninety_days() {
        let shared = Credentials::shared("d".into(), Key([1; 32]), Fingerprint([1; 32]));
        assert!(shared.is_due(0));
        let pair = Credentials::of_pair(KeyPair::new().unwrap(), 1000, Fingerprint([1; 32]));
        let old = 1000 + RENEWAL.as_secs();
        assert!(!pair.is_due(0), "a clock that went back renews nothing");
        assert!(!pair.is_due(old));
        assert!(pair.is_due(old + 1));
        let moving = Credentials {
            next: Some(Next {
                key: KeyPair::new().unwrap(),
                made: old,
            }),
            ..pair
        };
        assert!(!moving.is_due(old + 1), "one is under way");
    }

    /// The frames another implementation writes and reads, as they go over the wire.
    #[test]
    fn the_openings_of_a_device_with_a_key_pair_are_plain_json() {
        let next = KeyPair::new().unwrap().public();
        let connect = Opening::Connect { next: None };
        assert_eq!(connect.to_body(), br#"{"opening":"connect"}"#);
        let renewing = Opening::Connect { next: Some(next) };
        let text = format!(r#"{{"opening":"connect","next":"{}"}}"#, next.to_text());
        assert_eq!(Opening::from_body(text.as_bytes()), Some(renewing));
        assert_eq!(Answer::Enrolled.to_body(), br#"{"answer":"enrolled"}"#);
        let registered = format!(
            r#"{{"answer":"registered","device":"d","fingerprint":"{}"}}"#,
            "01".repeat(32)
        );
        assert!(
            matches!(Answer::from_body(registered.as_bytes()), Some(Answer::Registered { device, .. }) if device == "d")
        );
    }
}
