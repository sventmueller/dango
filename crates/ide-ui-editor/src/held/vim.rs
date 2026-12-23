//! What Vim holds for one editor (E105).

use ide_document::Revision;
use ide_vim::{Mode, Vim};
use objc2::rc::Retained;
use objc2_app_kit::NSTextField;

/// What Vim holds for one editor.
#[derive(Default)]
pub(crate) struct State {
    pub(crate) vim: Option<Vim>,
    /// The document's revision whose text Vim's copy holds, but for what is typed in Insert mode since.
    pub(crate) seen: Option<Revision>,
    /// Vim's own edits are being applied, which its copy already has.
    pub(crate) applying: bool,
    /// An undo group of an insert pass is open.
    pub(crate) grouping: bool,
    /// The mode shown last, to announce a change.
    pub(crate) shown: Option<Mode>,
    /// The mode in the status bar.
    pub(crate) label: Option<Retained<NSTextField>>,
    /// The system clipboard's change count Vim's registers last took.
    pub(crate) clipboard: isize,
    /// The document's lines end in CRLF, as its whole text showed when Vim last took it.
    pub(crate) crlf: bool,
    /// How the document closes once the key that typed `:q`, `:q!`, `:wq` or `:x` is handled.
    pub(crate) closing: Option<Closing>,
    /// The UTF-16 range of the last search's match, marked until `:noh`.
    pub(crate) marked: Option<std::ops::Range<usize>>,
}

/// How the editor's document closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Closing {
    /// Asking about unsaved changes, as ⌘W does.
    Ask,
    /// Giving unsaved changes up, with their copy against a crash.
    Discard,
    /// Once the file is written; with `false` only when there are unsaved changes, else as it is.
    Save(bool),
}
