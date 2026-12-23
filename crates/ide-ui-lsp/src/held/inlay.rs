//! The questions for inlay hints.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use ide_document::Revision;
use ide_ui_common::text_view::EditorSerial;

/// Where the inlay hint requests of the editors stand.
#[derive(Default)]
pub(crate) struct InlayRequests {
    /// The last question of each editor by serial, so that the answer to an older one is dropped.
    pub(crate) asked: RefCell<HashMap<EditorSerial, u64>>,
    pub(crate) next: Cell<u64>,
    /// The document revision the hints of each editor by serial belong to. While it holds, an answer for the lines on
    /// screen keeps the hints elsewhere, so scrolling back neither waits for them nor moves the text again.
    pub(crate) shown: RefCell<HashMap<EditorSerial, Revision>>,
    /// How often each editor by serial was asked again for a revision that got no hints.
    pub(crate) again: RefCell<HashMap<EditorSerial, (Revision, u32)>>,
}
