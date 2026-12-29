//! The secrets of one sign-in (RFC 7636).

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

use crate::Halt;

/// The secrets of one authorization code login: the verifier, its challenge, and the state that ties the browser's
/// answer to this login.
#[derive(Clone, PartialEq, Eq)]
pub struct Pkce {
    /// Sent only with the code exchange.
    pub verifier: String,
    /// Its S256 challenge, sent with the authorization.
    pub challenge: String,
    /// What the browser must bring back.
    pub state: String,
}

impl Pkce {
    /// A new verifier from 32 random bytes and a new state from 16.
    pub fn new() -> Result<Pkce, Halt> {
        Ok(Pkce::with(&random(32)?, &random(16)?))
    }

    pub fn with(verifier: &str, state: &str) -> Pkce {
        Pkce {
            verifier: verifier.to_string(),
            challenge: challenge(verifier),
            state: state.to_string(),
        }
    }
}

/// `count` random bytes in base64url without padding.
pub fn random(count: usize) -> Result<String, Halt> {
    let mut bytes = vec![0u8; count];
    fill_random(&mut bytes)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

#[cfg(target_vendor = "apple")]
fn fill_random(bytes: &mut [u8]) -> Result<(), Halt> {
    security_framework::random::SecRandom::default()
        .copy_bytes(bytes)
        .map_err(|e| Halt::Refused(e.to_string()))
}

#[cfg(not(target_vendor = "apple"))]
fn fill_random(bytes: &mut [u8]) -> Result<(), Halt> {
    getrandom::fill(bytes).map_err(|e| Halt::Refused(e.to_string()))
}

/// The S256 challenge of `verifier`: its SHA-256, base64url without padding.
pub fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_challenge_of_rfc_7636s_example_verifier_is_its_example_challenge() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let fresh = Pkce::new().unwrap();
        assert_eq!(fresh.verifier.len(), 43);
        assert!(
            (fresh.verifier.chars()).all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
            "{}",
            fresh.verifier.len()
        );
        assert_ne!(fresh.state, Pkce::new().unwrap().state);
    }
}
