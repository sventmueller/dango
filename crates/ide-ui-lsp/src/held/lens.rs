//! The code lenses of an editor.

/// What the code lenses of one editor are doing.
#[derive(Default)]
pub(crate) struct State {
    /// Counts questions, so that an answer to an older one is dropped.
    pub(crate) asked: u64,
    /// Whether the editor shows any.
    pub(crate) shown: bool,
}
