//! What an order keeps of the issue it came from.

use serde::{Deserialize, Serialize};

use crate::release::IssueRelease;

/// The issue an order came from, as it read when the order came in.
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
    /// Its title as it read when the order came in; empty where an older build made the order.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// Who released it for work, where someone did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<IssueRelease>,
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
            title: String::new(),
            release: None,
        }
    }

    /// The origin with the issue's `title`.
    #[must_use]
    pub fn titled(mut self, title: &str) -> IssueOrigin {
        self.title = title.to_string();
        self
    }

    /// The origin with `release`, which counts only while it covers the frozen title and text.
    #[must_use]
    pub fn released(mut self, release: IssueRelease) -> IssueOrigin {
        self.release = Some(release);
        self
    }

    /// The release that covers the frozen title and text.
    pub fn release(&self) -> Option<&IssueRelease> {
        self.release.as_ref().filter(|r| r.covers(&self.title, &self.body))
    }

    /// What tells this title and text apart from another state of the issue.
    pub fn state(&self) -> String {
        crate::release::state_hash(&self.title, &self.body)
    }

    /// Whether `body` is still the text the order froze.
    pub fn unchanged(&self, body: &str) -> bool {
        crate::hash::sha256_hex(body.as_bytes()) == self.hash
    }
}
