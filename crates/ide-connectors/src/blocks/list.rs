//! The list as it is published: a JSON file, and beside it the base64 of its Ed25519 signature, so that nothing is
//! parsed before the signature fits.

use std::{fmt, io};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};

use crate::book::Connection;

/// What the list says it is, as the same key signs updates too.
pub const PURPOSE: &str = "connector-block-list";

/// What the address of the signature ends in after that of the list.
pub const SIGNATURE_ENDING: &str = ".sig";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockList {
    pub purpose: String,
    /// Higher with every list.
    pub number: u64,
    pub blocked: Vec<Blocked>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blocked {
    /// The id of a recipe.
    pub recipe: String,
    /// The versions of the recipe; none for every one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<u32>,
    /// The reason in English, which users and agents read.
    pub why: String,
}

/// Why a list is not taken.
#[derive(Debug)]
pub enum NoList {
    Unreachable(io::Error),
    Status(u16),
    /// It has more bytes than this.
    TooLong(u64),
    /// What was kept of it cannot be read.
    Unreadable(io::Error),
    /// The signature is none, or that of another key or text.
    Signature,
    Malformed(serde_json::Error),
    /// It was signed as something else.
    Purpose(String),
    /// Its number is lower than that of the list there is.
    Older {
        number: u64,
        than: u64,
    },
    /// It differs from the list there is, which has the same number.
    Twice(u64),
}

impl fmt::Display for NoList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoList::Unreachable(why) | NoList::Unreadable(why) => why.fmt(f),
            NoList::Status(status) => write!(f, "the answer has status {status}"),
            NoList::TooLong(limit) => write!(f, "it is larger than {limit} bytes"),
            NoList::Signature => f.write_str("the signature does not fit"),
            NoList::Malformed(why) => why.fmt(f),
            NoList::Purpose(purpose) => write!(f, "it was signed as {purpose:?} and is no block list"),
            NoList::Older { number, than } => write!(f, "number {number} is older than {than}"),
            NoList::Twice(number) => write!(f, "there are two lists with the number {number}"),
        }
    }
}

impl std::error::Error for NoList {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            NoList::Unreachable(why) | NoList::Unreadable(why) => Some(why),
            NoList::Malformed(why) => Some(why),
            _ => None,
        }
    }
}

/// The list in `bytes`, if `signature` is that of `key` for them, both in base64.
pub fn read(bytes: &[u8], signature: &str, key: &str) -> Result<BlockList, NoList> {
    let decoded = |text: &str| STANDARD.decode(text.trim()).map_err(|_| NoList::Signature);
    UnparsedPublicKey::new(&ED25519, decoded(key)?)
        .verify(bytes, &decoded(signature)?)
        .map_err(|_| NoList::Signature)?;
    let list: BlockList = serde_json::from_slice(bytes).map_err(NoList::Malformed)?;
    if list.purpose != PURPOSE {
        return Err(NoList::Purpose(list.purpose));
    }
    Ok(list)
}

impl BlockList {
    /// Why `connection` is blocked. A recipe this build does not have is of no known version, so every one counts.
    pub(super) fn blocks(&self, connection: &Connection) -> Option<&str> {
        let id = connection.recipe.as_deref()?;
        let version = connection.recipe().map(|recipe| recipe.version);
        let names = |one: &&Blocked| {
            let is_named = version.is_none_or(|version| one.versions.contains(&version));
            one.recipe == id && (one.versions.is_empty() || is_named)
        };
        self.blocked.iter().find(names).map(|one| one.why.as_str())
    }
}
