//! What follows a move of the selection (SN-T6): what shows at the caret at once, what only reads where it is once per
//! frame, however often it moved in between.

use ide_core::signpost::name;
use objc2::DefinedClass;

#[cfg(not(feature = "lsp"))]
use crate::highlight::repaint;
use crate::util::step;
use crate::view::EditorTextView;
use crate::{blame, insets, multi, predict};

/// The selection moved and settled.
pub(crate) fn moved(view: &EditorTextView) {
    step(name!("selection: typing insets"), || insets::strip_typing(view));
    step(name!("selection: found match"), || clear_found(view));
    step(name!("selection: carets"), || multi::selection_changed(view));
    step(name!("selection: prediction"), || predict::moved(view));
    step(name!("selection: git conflict"), || crate::conflict::caret_moved(view));
    // Setting a file's text puts the cursor at its end for a moment, which is no place the user went to.
    if !view.ivars().applying.get() {
        step(name!("selection: navigation"), || {
            crate::host::tools().moved(view, false)
        });
    }
    if !view.ivars().due.selection.replace(true) {
        view.soon(objc2::sel!(ideSelectionSettled));
    }
}

/// What reads the selection once per frame: the blame at the line's end and the language server's breadcrumbs,
/// code actions and signature, each of which waits for a pause anyway; a command that asks the server about the
/// cursor calls it first, so the late move does not cancel its question.
pub(crate) fn settled(view: &EditorTextView) {
    if !view.ivars().due.selection.replace(false) {
        return;
    }
    step(name!("selection: blame"), || blame::cursor_moved(view));
    step(name!("selection: language server"), || {
        crate::lsp::selection_moved(view)
    });
}

fn clear_found(view: &EditorTextView) {
    if let Some(found) = view.clear_found() {
        repaint(view, &found);
    }
}

/// Gives the text of `view` its colours again, after the mark over `_range` went.
#[cfg(feature = "lsp")]
fn repaint(view: &EditorTextView, _range: &std::ops::Range<usize>) {
    if view.ivars().lsp.try_borrow_mut().is_ok() {
        crate::lsp::paint(view);
        return;
    }
    crate::editors::once_free(view, |view| crate::lsp::paint(view));
}
