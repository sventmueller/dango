//! What bounds a launch beyond its own choices.

use std::path::PathBuf;

/// What a work order's bounds put in place of a launch's own choices (feature `orders`).
#[derive(Debug, Clone, Default)]
pub(crate) struct Bounds {
    pub(crate) mode: &'static str,
    /// Tool rules added to the launch's.
    pub(crate) allowed: Vec<String>,
    pub(crate) disallowed: Vec<String>,
    /// Folders added to the launch's.
    pub(crate) dirs: Vec<PathBuf>,
    /// What `--settings` hands over instead of the sandbox switch.
    pub(crate) settings: String,
    /// Whether the `CLAUDE.md` files of the added folders load.
    pub(crate) added_claude_md: bool,
}
