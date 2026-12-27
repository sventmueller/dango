//! What this crate keeps in the running app and for each editor.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use ide_document::Revision;
use ide_lsp::lsp_types::Uri;
use ide_ui_common::back::{self, Shared};
use ide_ui_common::text_view::EditorSerial;
use objc2::rc::Weak;
use objc2_app_kit::NSView;

use crate::held::blocks::Blocks;
use crate::held::completion::Session;
use crate::held::marks::{Arriving, LineMarks, Mark};
use crate::held::outline::Crumb;
use crate::held::recent::Recent;
use crate::held::tokens::{Painted, Repaint};
use crate::held::{
    actions, agent_actions, commands, completion, formatting, hover, inlay, joint, lens, navigation, occurrences,
    packaged, servers, signature, snippets, status, symbols,
};
use crate::published::AgentDiagnostics;

/// What the language servers keep beyond one editor.
pub type State = Shared<Kept>;

/// The way back to the [`State`] from work on other threads.
pub(crate) type Way = back::Way<Kept>;

#[derive(Default)]
pub struct Kept {
    pub(crate) lsp_workspaces: servers::Workspaces,
    pub(crate) lsp_diagnostics: Arc<AgentDiagnostics>,
    pub(crate) agent_actions: agent_actions::Listed,
    pub(crate) server_leases: symbols::Leases,
    /// The servers started for agents that may still start, each by the folder of its window and its slot.
    pub(crate) agent_starts: RefCell<Vec<(PathBuf, u64)>>,
    pub(crate) inlay_requests: inlay::InlayRequests,
    pub(crate) formatting: formatting::Formatting,
    pub(crate) completion: completion::Completion,
    pub(crate) snippets: snippets::Snippets,
    pub(crate) signature_help: signature::ShownSignature,
    pub(crate) code_actions: actions::CodeActions,
    pub(crate) commands: RefCell<commands::Commands>,
    pub(crate) location_sheet: navigation::LocationSheets,
    pub(crate) joints: joint::Joints,
    /// The installations of tools, one for each whichever window asks.
    pub(crate) installs: RefCell<ide_lsp::Installs>,
    /// The folders whose checkers and formatters were looked for since the app started, with the language's name, and
    /// what was missing there.
    pub(crate) looked_for_tools: RefCell<BTreeMap<(PathBuf, String), Vec<ide_lsp::Install>>>,
    /// The checkers without a server of their own.
    pub(crate) checks: RefCell<ide_lsp::checks::Runs>,
    /// The choice the running servers of PHP were started by.
    pub(crate) php_server: RefCell<Option<ide_lsp::PhpServer>>,
    /// The project whose tools the app loads by itself for the first time, while the status bar says so.
    pub(crate) first_tools: RefCell<Option<PathBuf>>,
    /// The languages and servers of installed packages.
    pub(crate) packaged: packaged::Packaged,
    /// Whether editors show code lenses, read from the settings once and again after a change.
    pub(crate) code_lens_on: std::cell::Cell<Option<bool>>,
}

/// What the language server side knows about one editor.
#[derive(Default)]
pub struct ViewState {
    /// Tells editors apart in callbacks from other threads, which cannot hold a view.
    pub(crate) serial: EditorSerial,
    pub(crate) slot: Option<u64>,
    /// The second servers beside the main one: their slots and the document's language id for them.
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
    /// Whether `crumbs` are the server's, which the editor's own parse then leaves alone.
    pub(crate) server_crumbs: bool,
    pub(crate) actions: actions::State,
    /// The other places of the symbol at the caret.
    pub(crate) occurrences: occurrences::State,
    /// The code lenses above its lines.
    pub(crate) lens: lens::State,
    /// `marks` by line for a revision of the document, until the marks change.
    pub(crate) line_marks: Option<(Revision, Rc<LineMarks>)>,
    /// Diagnostics being converted off the main thread.
    pub(crate) arriving: Arriving,
    /// The latest edits, which diagnostics for an older version of the text follow.
    pub(crate) recent: Recent,
    /// A passing remark in the status bar, such as why a save went without formatting.
    pub(crate) note: Option<String>,
    /// The crate's state in the running app, handed to what the editor asks for.
    pub(crate) shared: State,
}

impl ViewState {
    /// What `state` keeps for the new editor `serial`.
    pub fn new(serial: EditorSerial, state: &State) -> ViewState {
        ViewState {
            serial,
            shared: state.clone(),
            ..ViewState::default()
        }
    }
}
