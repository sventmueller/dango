//! The keys a device proves itself with (docs/phase-32.md, E466): an Ed25519 pair, shown as a self-signed client
//! certificate of TLS, of which the server knows the public half alone, or the shared key of a device or a server from
//! before protocol 6.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use ring::signature::{ED25519, Ed25519KeyPair, KeyPair as _, UnparsedPublicKey};
#[cfg(any(feature = "server", test))]
use rustls::pki_types::CertificateDer;
use rustls::pki_types::PrivatePkcs8KeyDer;
use rustls::sign::CertifiedKey;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::Key;
use crate::opening::random;

/// How old a device's key pair gets before the device replaces it.
pub const RENEWAL: Duration = Duration::from_secs(90 * 24 * 60 * 60);

const PUBLIC: &str = "spki-sha256:";
const PAIR: &str = "ed25519-seed:";

/// What precedes the 32 bytes of an Ed25519 key in its DER SubjectPublicKeyInfo (RFC 8410 § 4).
const PUBLIC_DER: [u8; 12] = [0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00];
/// What precedes the 32 bytes of an Ed25519 seed in its DER PKCS #8 (RFC 8410 § 7).
const PRIVATE_DER: [u8; 16] = [
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
];

/// What a key signs as its word for `text`, which no signature of TLS can be mistaken for.
fn vouched_for(text: &str) -> String {
    format!("device-key vouches for\n{text}")
}

/// The public half of a device's key pair, as the SHA-256 of its DER SubjectPublicKeyInfo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublicKey([u8; 32]);

impl PublicKey {
    /// The key written as [`PublicKey::to_text`] does, `None` for anything else.
    pub fn from_text(text: &str) -> Option<PublicKey> {
        crate::unhex(text.strip_prefix(PUBLIC)?)?.try_into().ok().map(PublicKey)
    }

    /// The key as it goes over the wire and into files: `spki-sha256:` and the hash in hexadecimal.
    pub fn to_text(self) -> String {
        format!("{PUBLIC}{}", crate::hex(&self.0))
    }

    /// The id of the device that was registered with this key, the first half of the hash; it stays when the device
    /// renews its key.
    pub fn device_id(&self) -> String {
        crate::hex(self.0.get(..16).unwrap_or_default())
    }

    /// Whether `voucher`, as [`KeyPair::vouch`] wrote it, is this key's word for `text`.
    pub fn vouched(&self, text: &str, voucher: &str) -> bool {
        let Some((key, signature)) = voucher
            .split_once(':')
            .and_then(|(key, signature)| Some((crate::unhex(key)?, crate::unhex(signature)?)))
        else {
            return false;
        };
        key.len() == 32
            && PublicKey::of_info(&[PUBLIC_DER.as_slice(), &key].concat()) == *self
            && (UnparsedPublicKey::new(&ED25519, &key).verify(vouched_for(text).as_bytes(), &signature)).is_ok()
    }

    /// The key of an Ed25519 certificate, `None` for one of another kind or none at all.
    #[cfg(any(feature = "server", test))]
    pub(crate) fn of_certificate(certificate: &CertificateDer<'_>) -> Option<PublicKey> {
        let info = rustls::server::ParsedCertificate::try_from(certificate)
            .ok()?
            .subject_public_key_info();
        (info.len() == PUBLIC_DER.len() + 32 && info.starts_with(&PUBLIC_DER)).then(|| PublicKey::of_info(&info))
    }

    fn of_info(info: &[u8]) -> PublicKey {
        PublicKey(crate::Fingerprint::of(info).0)
    }
}

impl Serialize for PublicKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_text())
    }
}

impl<'de> Deserialize<'de> for PublicKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<PublicKey, D::Error> {
        let text = String::deserialize(deserializer)?;
        PublicKey::from_text(&text).ok_or_else(|| D::Error::custom("not a public key"))
    }
}

/// A device's key pair, whose private half never leaves the device.
#[derive(Clone, PartialEq, Eq)]
pub struct KeyPair {
    seed: [u8; 32],
    public: PublicKey,
}

impl std::fmt::Debug for KeyPair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "KeyPair({})", self.public.to_text())
    }
}

impl KeyPair {
    pub fn new() -> io::Result<KeyPair> {
        KeyPair::of_seed(random()?).ok_or_else(|| io::Error::other("no key pair could be made"))
    }

    pub fn public(&self) -> PublicKey {
        self.public
    }

    /// This pair's word for `text`: its whole public key, of which a [`PublicKey`] is only the hash, and its signature.
    pub fn vouch(&self, text: &str) -> Option<String> {
        let pair = Ed25519KeyPair::from_seed_unchecked(&self.seed).ok()?;
        let signature = pair.sign(vouched_for(text).as_bytes());
        Some(format!(
            "{}:{}",
            crate::hex(pair.public_key().as_ref()),
            crate::hex(signature.as_ref())
        ))
    }

    fn of_seed(seed: [u8; 32]) -> Option<KeyPair> {
        let pair = Ed25519KeyPair::from_seed_unchecked(&seed).ok()?;
        let info = [PUBLIC_DER.as_slice(), pair.public_key().as_ref()].concat();
        Some(KeyPair {
            seed,
            public: PublicKey::of_info(&info),
        })
    }

    fn from_text(text: &str) -> Option<KeyPair> {
        KeyPair::of_seed(crate::unhex(text.strip_prefix(PAIR)?)?.try_into().ok()?)
    }

    fn to_text(&self) -> String {
        format!("{PAIR}{}", crate::hex(&self.seed))
    }

    /// The pair with the self-signed certificate TLS shows for it, the same each time it is made.
    pub(crate) fn certified(&self) -> io::Result<Arc<CertifiedKey>> {
        let private = PrivatePkcs8KeyDer::from([PRIVATE_DER.as_slice(), &self.seed].concat());
        let signer =
            rcgen::KeyPair::from_pkcs8_der_and_sign_algo(&private, &rcgen::PKCS_ED25519).map_err(io::Error::other)?;
        let mut params = rcgen::CertificateParams::default();
        params.distinguished_name = rcgen::DistinguishedName::new();
        params.distinguished_name.push(rcgen::DnType::CommonName, "device");
        let certificate = params.self_signed(&signer).map_err(io::Error::other)?;
        let key = rustls::crypto::ring::sign::any_eddsa_type(&private).map_err(io::Error::other)?;
        Ok(Arc::new(CertifiedKey::new(vec![certificate.der().clone()], key)))
    }
}

impl Serialize for KeyPair {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_text())
    }
}

impl<'de> Deserialize<'de> for KeyPair {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<KeyPair, D::Error> {
        let text = String::deserialize(deserializer)?;
        KeyPair::from_text(&text).ok_or_else(|| D::Error::custom("not a key pair"))
    }
}

/// What a device proves itself with, as it keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Secret {
    /// The key it shares with the server.
    Shared(Key),
    Pair(KeyPair),
}

impl Secret {
    fn from_text(text: &str) -> Option<Secret> {
        KeyPair::from_text(text)
            .map(Secret::Pair)
            .or_else(|| Key::from_hex(text).map(Secret::Shared))
    }
}

impl Serialize for Secret {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Secret::Shared(key) => serializer.serialize_str(&key.to_hex()),
            Secret::Pair(pair) => pair.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Secret, D::Error> {
        let text = String::deserialize(deserializer)?;
        Secret::from_text(&text).ok_or_else(|| D::Error::custom("not a key"))
    }
}

/// What the server checks a device's proof against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKey {
    Shared(Key),
    Public(PublicKey),
}

impl DeviceKey {
    pub fn from_text(text: &str) -> Option<DeviceKey> {
        PublicKey::from_text(text)
            .map(DeviceKey::Public)
            .or_else(|| Key::from_hex(text).map(DeviceKey::Shared))
    }

    /// The key as the server's list of devices holds it; a build from before key pairs keeps the text as it is and
    /// takes it for no key.
    pub fn to_text(self) -> String {
        match self {
            DeviceKey::Shared(key) => key.to_hex(),
            DeviceKey::Public(key) => key.to_text(),
        }
    }
}

/// The keys a device may prove itself with now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceKeys {
    pub current: DeviceKey,
    /// The key that takes the place of `current` once the device proved it.
    pub next: Option<PublicKey>,
}

impl DeviceKeys {
    /// Whether `public` is one of these.
    pub fn include(&self, public: PublicKey) -> bool {
        self.current == DeviceKey::Public(public) || self.next == Some(public)
    }

    /// Whether `proof` is the one of the shared key, where the device still has one.
    #[cfg(any(feature = "server", test))]
    pub(crate) fn proven(&self, binding: &[u8; 32], proof: &str) -> bool {
        matches!(&self.current, DeviceKey::Shared(key) if crate::opening::proof_holds(key, binding, proof))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pairs_certificate_carries_the_key_the_server_knows() {
        let pair = KeyPair::new().unwrap();
        let shown = pair.certified().unwrap();
        assert_eq!(PublicKey::of_certificate(&shown.cert[0]), Some(pair.public()));
        assert_eq!(pair.certified().unwrap().cert, shown.cert, "the same each time");
        let name = b"device";
        assert!(shown.cert[0].windows(name.len()).any(|bytes| bytes == name));
        assert_eq!(PublicKey::of_certificate(&CertificateDer::from(vec![1, 2, 3])), None);
        let other = rcgen::generate_simple_self_signed(Vec::new()).unwrap();
        assert_eq!(
            PublicKey::of_certificate(other.cert.der()),
            None,
            "a key of another kind"
        );
    }

    /// The key pair of RFC 8410 § 10.3, whose hash any other implementation gets as well.
    #[test]
    fn the_key_is_the_hash_of_the_standards_encoding() {
        let seed = crate::unhex("d4ee72dbf913584ad5b6d8f1f769f8ad3afe7c28cbf1d4fbe097a88f44755842").unwrap();
        let info = "302a300506032b657003210019bf44096984cdfe8541bac167dc3b96c85086aa30b6b6cb0c5c38ad703166e1";
        let pair = KeyPair::of_seed(seed.try_into().unwrap()).unwrap();
        assert_eq!(pair.public(), PublicKey::of_info(&crate::unhex(info).unwrap()));
    }

    #[test]
    fn keys_read_back_from_their_text_and_nothing_else_does() {
        let pair = KeyPair::new().unwrap();
        let text = pair.to_text();
        assert!(KeyPair::from_text(&text).unwrap() == pair);
        let (short, _) = text.split_at(text.len() - 2);
        assert!(KeyPair::from_text(short).is_none());
        assert_eq!(PublicKey::from_text(&pair.public().to_text()), Some(pair.public()));
        assert_eq!(DeviceKey::from_text(""), None);
        assert_eq!(pair.public().device_id().len(), 32);
        assert!(!format!("{:?}", Secret::Pair(pair)).contains(PAIR));
    }

    #[test]
    fn a_key_vouches_for_a_text_and_nobody_else_can() {
        let (pair, other) = (KeyPair::new().unwrap(), KeyPair::new().unwrap());
        let word = pair.vouch("the next key").unwrap();
        assert!(pair.public().vouched("the next key", &word));
        assert!(!pair.public().vouched("another key", &word));
        assert!(!other.public().vouched("the next key", &word));
        let (key, _) = word.split_once(':').unwrap();
        let (_, signature) = other
            .vouch("the next key")
            .unwrap()
            .split_once(':')
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
            .unwrap();
        assert!(!pair.public().vouched("the next key", &format!("{key}:{signature}")));
        for nonsense in ["", ":", key, "zz:zz"] {
            assert!(!pair.public().vouched("the next key", nonsense), "{nonsense}");
        }
    }

    /// What a build from before key pairs makes of such a key: none, rather than a wrong one.
    #[test]
    fn a_public_key_reads_as_no_shared_key() {
        let text = DeviceKey::Public(KeyPair::new().unwrap().public()).to_text();
        assert_eq!(Key::from_hex(&text), None);
    }
}
