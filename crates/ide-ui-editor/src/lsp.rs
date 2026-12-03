//! The language servers of the editor, from `ide-ui-lsp`, and what the editor asks of them beyond it.

use std::ops::Range;

use objc2::DefinedClass;

pub(crate) use ide_ui_lsp::*;

use crate::EditorTextView;

/// The status bar below an editor, the servers' own.
pub(crate) mod status {
    pub(crate) use ide_ui_lsp::status::*;
    use objc2_app_kit::NSView;

    /// Holds `bar` at its height.
    pub(crate) fn hold_height(bar: &NSView) {
        bar.heightAnchor().constraintEqualToConstant(HEIGHT).setActive(true);
    }
}

/// Saves `view` as ⌘S does, formatted before where its language server does that.
pub(crate) fn save_soon(view: &EditorTextView) {
    save(view, Box::new(|view| view.save_soon()));
}

/// Gives the text of `view` its colours again, after the mark over `range` went.
pub(crate) fn repaint(view: &EditorTextView, _range: &Range<usize>) {
    if view.ivars().lsp.try_borrow_mut().is_ok() {
        paint(view);
        return;
    }
    let serial = view.serial();
    crate::util::main_soon(move || {
        if let Some(view) = crate::find_editor(serial) {
            paint(&*view);
        }
    });
}
