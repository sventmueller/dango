//! The editor's open documents as an agent's tools see them, without the agent: the app answers, the own agent
//! (`ide-agent`) asks before it writes a file.

use std::path::Path;

/// The documents the editor holds open.
pub trait Buffers: Send + Sync {
    /// Whether an editor shows the file at `path`, a resolved path, with changes not saved yet; `None` when the editor
    /// did not answer in time, which a write takes as a refusal.
    fn unsaved(&self, path: &Path) -> Option<bool>;
}
