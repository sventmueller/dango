//! What the self-test reads from and does with the parts of `lib.rs`, kept out of its production code.

use objc2_foundation::NSPoint;

use super::*;

pub use crate::encoding::{encoding_label, open_with_encoding};
pub use crate::highlight::{BracketSeen, brackets_shown, colours_painted};
#[cfg(feature = "lsp")]
pub use crate::lenses::lens_rows;
pub use crate::local_history::{
    HistorySeen, history_sheet, history_versions, pick_history_version, restore_history_version,
};
pub use crate::output::output_field;
pub use crate::overlay::LAID_OUT;

mod hooks;

pub use hooks::*;

/// Scrolls `view` so that the line holding byte `byte` is the first on screen.
pub fn scroll_to_byte(view: &EditorTextView, byte: usize) {
    if let Some(y) = byte_y(view, byte) {
        view.scrollPoint(NSPoint::new(view.visibleRect().origin.x, y));
    }
}
