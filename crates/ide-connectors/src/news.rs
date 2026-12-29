//! What is new at a source (docs/phase-42.md, E614): the server asks by itself, so an agent starts only where there is
//! something to do. A source either lists all it has, told apart by an id, or numbers its entries in their order.

use serde::{Deserialize, Serialize};

/// How the entries of an action's answer are told apart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    /// The field of each entry that no other has.
    pub id: String,
    /// Whether the source lists only its latest entries, so some may come and go between two looks.
    #[serde(default)]
    pub gaps: bool,
}

/// An entry of a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub text: String,
}

/// How far a source with numbers was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Since {
    /// What the source calls its numbering.
    pub era: String,
    pub mark: u64,
    /// How many entries there is room for.
    pub room: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// All the source lists now.
    All(Vec<Entry>),
    /// Those after the mark that was asked for, the oldest first, and the mark after them. None come with a first
    /// look or a new numbering, which only finds where to begin.
    After {
        era: String,
        mark: u64,
        entries: Vec<Entry>,
    },
}
