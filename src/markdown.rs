//! What the app adds to the editor's Markdown (E59): the File menu's entries, the document the format bar of a window
//! tab is about (E195), and the preview that opens with a document.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSMenuItem;

pub(crate) use ide_ui_editor::markdown::*;
#[cfg(feature = "selftest")]
pub(crate) use ide_ui_editor::probe::markdown::{perform, validate};

/// The File menu's entries for Markdown documents: the exports and, where Splat is installed, opening it there.
pub(crate) fn file_items(mtm: MainThreadMarker) -> Vec<Retained<NSMenuItem>> {
    vec![export_menu(mtm), open_in_splat_menu_item(mtm)]
}
