//! What this crate keeps in the running app and for each editor.

use std::rc::Rc;
use std::sync::Arc;

use ide_document::Revision;
use ide_lsp::lsp_types::Uri;
use ide_ui_common::text_view::EditorSerial;
use objc2::rc::Weak;
use objc2_app_kit::NSView;

use crate::held::blocks::Blocks;
use crate::held::completion::Session;
use crate::held::marks::{Arriving, LineMarks, Mark};
use crate::held::outline::Crumb;
use crate::held::tokens::{Painted, Repaint};
use crate::held::{
    actions, agent_actions, completion, formatting, hover, inlay, joint, lens, navigation, occurrences, servers,
    signature, status, symbols,
};
use crate::published::AgentDiagnostics;

/// What the language servers keep beyond one editor.
#[derive(Default)]
pub struct State {
    pub(crate) lsp_workspaces: servers::Workspaces,
    pub(crate) lsp_diagnostics: Arc<AgentDiagnostics>,
    pub(crate) agent_actions: agent_actions::Listed,
    pub(crate) server_leases: symbols::Leases,
    pub(crate) inlay_requests: inlay::InlayRequests,
    pub(crate) formatting: formatting::Formatting,
    pub(crate) completion: completion::Completion,
    pub(crate) signature_help: signature::ShownSignature,
    pub(crate) code_actions: actions::CodeActions,
    pub(crate) location_sheet: navigation::LocationSheets,
    pub(crate) joints: joint::Joints,
    /// Whether editors show code lenses, read from the settings once and again after a change (E372).
    pub(crate) code_lens_on: std::cell::Cell<Option<bool>>,
}

/// What the language server side knows about one editor.
#[derive(Default)]
pub struct ViewState {
    /// Tells editors apart in callbacks from other threads, which cannot hold a view.
    pub(crate) serial: EditorSerial,
    pub(crate) slot: Option<u64>,
    /// The second servers beside the main one (E140): their slots and the document's language id for them.
    pub(crate) companions: Vec<(u64, String)>,
    pub(crate) uri: Option<Uri>,
    pub(crate) marks: Blocks<Mark>,
    pub(crate) tokens: Blocks<Painted>,
    /// What edits since the last painting changed of the colours: the stretches to paint again, and whether the lines on
    /// screen need it as a whole, after scrolling.
    pub(crate) repaint: Repaint,
    pub(crate) snippet: Option<Session>,
    pub(crate) status: Option<status::Bar>,
    pub(crate) hover: hover::State,
    pub(crate) squiggles: Option<Weak<NSView>>,
    pub(crate) crumbs: Blocks<Crumb>,
    /// Whether `crumbs` are the server's, which the editor's own parse then leaves alone (E233).
    pub(crate) server_crumbs: bool,
    pub(crate) actions: actions::State,
    /// The other places of the symbol at the caret (E370).
    pub(crate) occurrences: occurrences::State,
    /// The code lenses above its lines (E372).
    pub(crate) lens: lens::State,
    /// `marks` by line for a revision of the document, until the marks change.
    pub(crate) line_marks: Option<(Revision, Rc<LineMarks>)>,
    /// Diagnostics being converted off the main thread.
    pub(crate) arriving: Arriving,
    /// A passing remark in the status bar, such as why a save went without formatting.
    pub(crate) note: Option<String>,
    /// The crate's state in the running app, handed to what the editor asks for (E143).
    pub(crate) shared: Rc<State>,
}
