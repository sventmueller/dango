//! SHA-256 as lowercase hex, the form fingerprints and confirmations are kept in.

use std::fmt::Debug;

use serde::Serialize;
use sha2::{Digest, Sha256};

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// The SHA-256 of `value`'s JSON; struct fields serialise in declaration order and maps here are ordered, so equal
/// values hash equal.
pub(crate) fn hash_json(value: &(impl Serialize + Debug)) -> String {
    match serde_json::to_vec(value) {
        Ok(json) => sha256_hex(&json),
        Err(error) => {
            ide_core::diag::report("Serialising a value to hash it", error);
            // Two values that cannot be written must not hash equal, or one is confirmed or accepted for the other.
            sha256_hex(format!("{value:?}").as_bytes())
        }
    }
}

#[cfg(test)]
mod tests {
    #[derive(Debug, serde::Serialize)]
    struct Unwritable(std::collections::BTreeMap<(u8, u8), u8>);

    #[test]
    fn values_that_cannot_be_written_do_not_hash_equal() {
        let hash = |n: u8| super::hash_json(&Unwritable([((n, n), n)].into()));
        assert_ne!(hash(1), hash(2));
    }

    #[test]
    fn sha256_of_nothing() {
        assert_eq!(
            super::sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }
}
