//! What an order keeps of the issue it came from.

use serde::{Deserialize, Serialize};

/// The issue an order came from, as it read when the order came in (E176, E177).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueOrigin {
    /// The issue's page, which also tells it apart across repositories.
    pub url: String,
    /// The number the project shows.
    pub number: u64,
    pub author: Option<String>,
    /// Its description as it read when the order came in.
    pub body: String,
    /// The SHA-256 of `body`, to tell a later change of the issue.
    pub hash: String,
}

impl IssueOrigin {
    /// The origin of the issue `number` at `url` by `author`, its description `body` frozen with its hash.
    pub fn freeze(url: &str, number: u64, author: Option<&str>, body: &str) -> IssueOrigin {
        IssueOrigin {
            url: url.to_string(),
            number,
            author: author.map(str::to_string),
            body: body.to_string(),
            hash: crate::hash::sha256_hex(body.as_bytes()),
        }
    }

    /// Whether `body` is still the text the order froze.
    pub fn unchanged(&self, body: &str) -> bool {
        crate::hash::sha256_hex(body.as_bytes()) == self.hash
    }
}
