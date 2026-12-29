//! The work of the central workspace's own automations (docs/phase-43.md, E631): a reminder, which only tells the user
//! something, and a brief, which sums up for the user alone what is new.

use serde::{Deserialize, Serialize};

use crate::connected::{MOST_USES, Source};

/// The longest text of a reminder, in bytes.
pub const LONGEST_REMINDER: usize = 2000;

/// A report the central workspace writes for the user alone. The server brings all it is about beforehand; the model
/// that words it has no tools, and nothing of it goes anywhere else.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Brief {
    /// What it is to sum up.
    pub text: String,
    /// Reading actions of connected services, each called with its fixed arguments alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<Source>,
    /// How the projects stand that the central workspace sees.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub projects: bool,
    /// The events and reminders of the user's Mac.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub calendar: bool,
    /// The chats of the user's Mac they released.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub messages: bool,
}

impl Brief {
    /// Whether a server can write it, however long its text is.
    pub(crate) fn is_valid(&self) -> bool {
        let named = |source: &Source| !source.connection.trim().is_empty() && !source.action.trim().is_empty();
        let reads = self.projects || self.calendar || self.messages || !self.sources.is_empty();
        // It runs at its times and never by what a stranger sends.
        let waits = self.sources.iter().any(|source| source.news);
        !self.text.trim().is_empty()
            && self.sources.len() <= MOST_USES
            && self.sources.iter().all(named)
            && reads
            && !waits
    }
}
