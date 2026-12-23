//! The roles agents take in an order (E162).

use serde::{Deserialize, Serialize};

/// A role an agent takes in an order (E162).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Writes the specification, read-only.
    Planner,
    /// Writes in the worktree.
    Builder,
    /// Judges against the criteria, read-only.
    Reviewer,
    /// Reads and sums up, cheap or local.
    Scout,
}

impl Role {
    pub const ALL: [Role; 4] = [Role::Planner, Role::Builder, Role::Reviewer, Role::Scout];

    /// The key in the workflow file and settings.
    pub fn key(self) -> &'static str {
        match self {
            Role::Planner => "planner",
            Role::Builder => "builder",
            Role::Reviewer => "reviewer",
            Role::Scout => "scout",
        }
    }

    pub fn from_key(key: &str) -> Option<Role> {
        Role::ALL.into_iter().find(|role| role.key() == key)
    }

    /// Whether the role only reads (E173).
    pub fn reads_only(self) -> bool {
        self != Role::Builder
    }
}
