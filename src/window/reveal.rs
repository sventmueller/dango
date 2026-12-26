//! Showing a line of a file in a window.

use std::path::Path;

use super::WindowController;

/// Opens `path` in `c`'s window with the caret at the start of `line`, counted from 0.
pub(crate) fn reveal_line_in(c: &WindowController, path: &Path, line: usize) {
    c.tabs().open_file(path);
    // The keyboard focus stays where it is, such as in the list of frames the user goes through.
    crate::editor::with_opened(c.context().editor(), c, path, move |editor| {
        let at = {
            let document = editor.document();
            let text = document.text();
            let byte = text.offset(line, 0, ide_document::Unit::Utf16).ok();
            byte.and_then(|byte| text.byte_to_utf16(byte).ok())
        };
        if let Some(at) = at {
            editor.setSelectedRange(objc2_foundation::NSRange::new(at, 0));
            editor.scrollRangeToVisible(objc2_foundation::NSRange::new(at, 0));
        }
    });
}
