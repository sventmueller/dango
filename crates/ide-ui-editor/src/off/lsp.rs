//! The editor without language servers: nothing to ask and nothing to paint over the editor's own colours.

use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;

use ide_document::Change;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2_app_kit::{NSColor, NSEvent};
use objc2_foundation::NSRect;

use crate::EditorTextView;

pub(crate) mod status;

/// How serious a diagnostic is; there is none.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Severity {}

impl Severity {
    pub(crate) fn color(self) -> Retained<NSColor> {
        match self {}
    }
}

pub(crate) fn attach(_view: &EditorTextView) {}

pub(crate) fn opened(_view: &EditorTextView) {}

pub(crate) fn closed(_view: &EditorTextView) {}

pub(crate) fn saved(_view: &EditorTextView) {}

pub(crate) fn changed(_view: &EditorTextView, _change: &Change) {}

pub(crate) fn typed(_view: &EditorTextView, _text: &AnyObject) {}

pub(crate) fn scrolled(_view: &EditorTextView) {}

pub(crate) fn selection_moved(_view: &EditorTextView) {}

pub(crate) fn mouse_moved(_view: &EditorTextView, _event: &NSEvent) {}

pub(crate) fn paint(_view: &EditorTextView) {}

pub(crate) fn paint_tokens(_view: &EditorTextView, _range: &Range<usize>) {}

pub(crate) fn follow_squiggles(_view: &EditorTextView) {}

pub(crate) fn after_command(_view: &EditorTextView, _command: Sel) {}

pub(crate) fn place_bulb<T>(_view: &EditorTextView, _column: &T, _bulb: Option<NSRect>) {}

pub(crate) fn command(_view: &EditorTextView, _command: Sel) -> bool {
    false
}

pub(crate) fn complete(_view: &EditorTextView) -> bool {
    false
}

pub(crate) fn command_click(_view: &EditorTextView, _event: &NSEvent) -> bool {
    false
}

pub(crate) fn validate(_view: &EditorTextView, _action: Option<Sel>) -> Option<bool> {
    None
}

pub(crate) fn bulb_line(_view: &EditorTextView) -> Option<usize> {
    None
}

pub(crate) fn line_marks(_view: &EditorTextView) -> Rc<BTreeMap<usize, (Severity, String)>> {
    Rc::default()
}

/// Runs `then` with `view` at once, since nothing formats it before.
pub(crate) fn save(view: &EditorTextView, then: Box<dyn FnOnce(&EditorTextView)>) {
    then(view);
}

/// Saves `view` as ⌘S does.
pub(crate) fn save_soon(view: &EditorTextView) {
    crate::save_soon(view, false);
}

/// Gives the UTF-16 range `range` of `view` its own colours again, after the mark over it went.
pub(crate) fn repaint(view: &EditorTextView, range: &Range<usize>) {
    crate::highlight::repaint(view, range);
}

/// Moves `range` with `change`; whether it is still there.
pub(crate) fn follow(range: &mut Range<usize>, change: &Change) -> bool {
    change.carry(range)
}

/// Replaces `edits`, UTF-16 ranges that do not overlap, as one undoable step; whether the view took every one.
pub(crate) fn apply_text_edits(view: &EditorTextView, edits: Vec<(Range<usize>, String)>) -> bool {
    view.storage().is_some_and(|storage| {
        ide_ui_common::text_view::apply_edits(view, &storage, ide_document::back_to_front(edits))
    })
}

/// The inlay hints' menu items, which do not exist.
pub(crate) mod inlay {
    use objc2_app_kit::NSMenuItem;

    use crate::EditorTextView;

    pub(crate) fn validate(_view: &EditorTextView, _item: &NSMenuItem) -> Option<bool> {
        None
    }
}
