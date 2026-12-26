//! The columns beside the text and the headers over it, drawn again together.

use objc2::DefinedClass;

use crate::view::EditorTextView;

/// Redraws the line number column of `view`, after its diagnostics or tests changed, once for any number of asks in a
/// turn of the run loop.
pub fn redraw_gutter(view: &EditorTextView) {
    if view.ivars().around.due.replace(true) {
        return;
    }
    crate::editors::once_free(view, |view| {
        view.ivars().around.due.set(false);
        view.parts().redraw_columns(view);
    });
}
