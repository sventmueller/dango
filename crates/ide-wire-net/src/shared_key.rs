//! The key a device shares with its server, and the proof it gives of it.

use ring::hmac;
use ring::rand::{SecureRandom as _, SystemRandom};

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

pub(crate) fn random<const N: usize>() -> std::io::Result<[u8; N]> {
    let mut bytes = [0u8; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| std::io::Error::other("the system has no randomness"))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BINDING: [u8; 32] = [7; 32];

    #[test]
    fn a_proof_holds_for_its_key_and_session_only() {
        let key = Key::new().unwrap();
        let proof = proof(&key, &BINDING);
        assert!(proof_holds(&key, &BINDING, &proof));
        assert!(!proof_holds(&key, &[8; 32], &proof));
        assert!(!proof_holds(&Key::new().unwrap(), &BINDING, &proof));
        assert!(!proof_holds(&key, &BINDING, "zz"));
    }
}
