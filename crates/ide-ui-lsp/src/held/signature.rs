//! The signature help on view.

use std::cell::{Cell, RefCell};

use ide_document::Revision;
use ide_lsp::Ticket;
use ide_lsp::lsp_types::SignatureHelp;
use ide_ui_common::text_view::EditorSerial;
use objc2::rc::Retained;
use objc2_app_kit::{NSPanel, NSTextField};

/// The window and what it shows; one for the app, as only one editor has the keyboard.
pub(crate) struct Help {
    pub(crate) panel: Retained<NSPanel>,
    pub(crate) field: Retained<NSTextField>,
    pub(crate) view: Cell<Option<EditorSerial>>,
    pub(crate) shown: RefCell<Option<SignatureHelp>>,
    /// The signature shown, which ↑ and ↓ change.
    pub(crate) active: Cell<usize>,
    /// Counts questions, so that an answer to an older one is dropped.
    pub(crate) asked: Cell<u64>,
    /// The last question, for the server to stop working on it once another or closing the window replaced it.
    pub(crate) ticket: RefCell<Option<Ticket>>,
    /// The revision and cursor the last question was about, so a cursor that rests is not asked about twice.
    pub(crate) about: Cell<(Revision, usize)>,
    /// The parameter VoiceOver read last.
    pub(crate) announced: RefCell<String>,
}

#[derive(Default)]
pub(crate) struct ShownSignature {
    pub(crate) help: RefCell<Option<std::rc::Rc<Help>>>,
}
