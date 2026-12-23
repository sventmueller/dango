//! Where an order's worktree lies.

use serde::{Deserialize, Serialize};

/// Where an order's worktree lies (E188).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeLocation {
    /// In the app's data folder.
    #[default]
    DataFolder,
    /// Beside the repository, so `../x` path dependencies resolve.
    Sibling,
}
