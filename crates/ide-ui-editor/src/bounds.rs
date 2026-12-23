//! Where an editor takes edits: anywhere, but for an excerpt of a review, whose edits stay within its lines (E368), and
//! for one of two copies of a file whose other copy holds unsaved changes.

use std::path::Path;

use ide_document::Change;
use objc2::DefinedClass;
use objc2::rc::Retained;
use objc2_foundation::NSRange;

use crate::editors::is_excerpt;
use crate::followers::Turn;
use crate::view::{EditorTextView, Follower};

/// Whether `view` may change the text in `range`, in UTF-16 code units: anywhere, unless it is an excerpt, whose edits
/// stay within its lines, or another copy of its file holds unsaved changes. A change of the model the view follows
/// is already made and always may.
pub(crate) fn allows(view: &EditorTextView, range: NSRange) -> bool {
    if view.ivars().applying.get() {
        return true;
    }
    if !sole_copy(view) {
        return false;
    }
    let Some(bounds) = view.ivars().excerpt.bounds.get() else {
        return true;
    };
    let document = view.document();
    let text = document.text();
    let line = |utf16: usize| text.utf16_to_byte(utf16).ok().map(|byte| text.line_of(byte));
    match (line(range.location), line(range.location + range.length)) {
        (Some(start), Some(end)) => bounds.holds(start, end),
        _ => false,
    }
}

/// Whether `view` may make `edits` one after the other, each as the lines it replaces and the last line of what takes
/// their place, as Vim's replacements do, which go to the model before the view.
pub(crate) fn allows_lines(view: &EditorTextView, edits: impl IntoIterator<Item = (usize, usize, usize)>) -> bool {
    if !sole_copy(view) {
        return false;
    }
    view.ivars()
        .excerpt
        .bounds
        .get()
        .is_none_or(|bounds| bounds.hold_all(edits))
}

/// Whether no other editor of the file of `view` holds unsaved changes, where one of the two is an excerpt.
fn sole_copy(view: &EditorTextView) -> bool {
    !copies(view).iter().any(|other| other.document().is_dirty())
}

/// The other editors that hold a copy of the text of `view`, where one of the two is an excerpt.
pub(crate) fn copies(view: &EditorTextView) -> Vec<Retained<EditorTextView>> {
    let Some(path) = view.document().path().map(Path::to_path_buf) else {
        return Vec::new();
    };
    let mine = is_excerpt(view);
    let mut others = view.cx().editors().live();
    others.retain(|other| {
        !std::ptr::eq(&**other, view) && (mine || is_excerpt(other)) && other.document().path() == Some(path.as_path())
    });
    others
}

/// The lines an excerpt is bound to move with the text.
pub(crate) const BOUNDS: Follower = Follower::each(ide_core::signpost::name!("edit: excerpt"), Turn::Track, shift);

/// The lines of the excerpt `view` follow `change`.
pub(crate) fn shift(view: &EditorTextView, change: &Change) {
    let held = &view.ivars().excerpt.bounds;
    if let Some(bounds) = held.get() {
        held.set(Some(bounds.after(
            change.start.line,
            change.old_end.line,
            change.new_end.line,
        )));
    }
}
