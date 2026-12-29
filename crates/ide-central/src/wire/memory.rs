//! What the central agent remembers, all of which the user reads and changes.

use serde::{Deserialize, Serialize};

use super::Marks;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    /// What the user wants of the agent, in Markdown, which only they write.
    pub instructions: String,
    /// The proposed ones first, then the latest.
    pub notes: Vec<Note>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub id: String,
    /// In Markdown.
    pub text: String,
    /// The agent proposes it; it counts for nothing until the user accepts it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub proposed: bool,
    #[serde(default, skip_serializing_if = "Marks::is_none")]
    pub marks: Marks,
    /// When it was written last, in seconds since 1970.
    pub at: u64,
}

/// What something said before, for 30 days, the latest first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Versions {
    pub versions: Vec<Version>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub text: String,
    /// When it was replaced, in seconds since 1970.
    pub until: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Export {
    pub files: Vec<ExportedFile>,
    /// What to ask with for more; none after the last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportedFile {
    pub name: String,
    /// In Markdown.
    pub text: String,
}
