//! What the bar above an editor says about its file, and the bar's views.

use ide_document::FileContent;
use ide_document::git_conflict::GitConflict;
use ide_git::Conflict;
use objc2::rc::Retained;
use objc2_app_kit::{NSBox, NSLayoutConstraint, NSStackView, NSTextField};

/// What the bar is about.
pub(crate) enum State {
    /// The file holds this version, which differs from the one the editor's text started from.
    Changed(FileContent),
    /// A merge marked this many places where both sides changed the same lines.
    Marked(usize),
    /// git left the file with conflicts, which the user resolves place by place (E345).
    Git(Box<Resolving>),
    Removed,
}

/// The views of the bar, which takes no room while it is hidden.
pub(crate) struct Bar {
    pub(crate) view: Retained<NSBox>,
    pub(crate) message: Retained<NSTextField>,
    pub(crate) buttons: Retained<NSStackView>,
    pub(crate) collapsed: Retained<NSLayoutConstraint>,
}

/// A file with git conflicts being resolved in its editor.
pub(crate) struct Resolving {
    pub(crate) kind: Conflict,
    pub(crate) model: GitConflict,
    /// Conflict markers were still in the text when the user last marked the file resolved.
    pub(crate) markers_left: bool,
    /// The place whose choices the bar offers, the one at the caret when it was last looked at.
    pub(crate) offered: Option<usize>,
}
