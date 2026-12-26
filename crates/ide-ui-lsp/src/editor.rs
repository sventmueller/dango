//! The editor as the language servers reach it: a text view with its document, its window's folder and the state
//! this module keeps for it, and the few things of the editor's own that a server's answer changes.

use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::WorkspaceId;
use std::cell::{Ref, RefCell, RefMut};
use std::ops::{Deref, Range};
use std::path::PathBuf;
use std::rc::Rc;

use ide_document::{Change, Document};
use ide_lsp::lsp_types::{FormattingOptions, SymbolKind};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2_app_kit::{NSStackView, NSTextStorage, NSTextView};

use crate::state::ViewState;

/// Receives an editor once its restored file is available.
pub type Ready = Box<dyn FnOnce(Box<dyn Editor>)>;

/// An editor; it is the text view it shows its document in.
pub trait Editor: Deref<Target = NSTextView> {
    /// Tells this editor apart from every other one in callbacks that cannot hold a view.
    fn serial(&self) -> EditorSerial;
    /// What the language servers keep about this editor.
    fn lsp(&self) -> &RefCell<ViewState>;
    fn document(&self) -> Ref<'_, Document>;
    fn document_mut(&self) -> RefMut<'_, Document>;
    /// The folder of the editor's window, if it shows one.
    fn project_root(&self) -> Option<PathBuf>;
    /// The editor's window, by its id.
    fn workspace_id(&self) -> Option<WorkspaceId>;
    /// Sends the editor `selector` after `delay` seconds, once however often it is asked meanwhile.
    fn later(&self, selector: Sel, delay: f64);
    /// The text view's storage, unless the view has none yet.
    fn storage(&self) -> Option<Retained<NSTextStorage>>;
    /// Makes `changes` of the document in the text view, as one undo step.
    fn apply_model_changes(&self, changes: &[Change]);
    /// Selects every one of the UTF-16 ranges `places`, the first as the view's own, so that typing goes to each.
    fn select_places(&self, places: Vec<Range<usize>>);
    /// Marks the match the search panel revealed again, which painting colours took off.
    fn paint_found(&self);
    /// Gives the UTF-16 range `range` the editor's own colours again, which the server's then paint over.
    fn paint_under_server(&self, range: &Range<usize>);
    /// Draws the text of the UTF-16 range `range` anew, whose colours changed after TextKit drew it.
    fn redraw_text(&self, range: &Range<usize>);
    /// Draws the line numbers anew, which show the diagnostics.
    fn redraw_gutter(&self);
    /// The diagnostics changed; the line ends show them anew.
    fn diagnostics_changed(&self);
    /// Draws the minimap anew, which shows the diagnostics and colours.
    fn redraw_minimap(&self);
    /// The UTF-16 range of the lines on screen, with a margin.
    fn visible_utf16(&self) -> Range<usize>;
    /// Whether a fold hides the UTF-16 offset `offset`.
    fn hidden_by_fold(&self, offset: usize) -> bool;
    /// The server's folding ranges, as first line and last hidden line, or `None` for the indentation's.
    fn set_server_folds(&self, ranges: Option<Vec<(usize, usize)>>);
    /// The symbols of the editor's own parse (E233), for the menu of the file's symbols when the server has none.
    fn parsed_symbols(&self) -> Vec<SymbolRow>;
    fn has_parsed_symbols(&self) -> bool;
    /// Saves the document as ⌘S does, once formatting is done.
    fn save_soon(&self);
    /// Keeps the document from being written until `release_saves` and tells `then` once no write of it runs; saves asked
    /// for meanwhile wait. Where `then` says that nobody waits for it any more, they are let go at once.
    fn hold_saves(&self, then: Box<dyn FnOnce() -> bool>);
    /// Lets the saves begin that `hold_saves` made wait.
    fn release_saves(&self);
    /// The document's file moved; tab, title and colours follow.
    fn path_changed(&self);
    /// The languages installed packages bring changed; colours from their grammars follow.
    fn packages_changed(&self);
    /// The indentation a formatter should keep: its width and whether it uses spaces.
    fn formatting_options(&self) -> FormattingOptions;
    /// Lays the overlay of fold placeholders and further carets out again.
    fn follow_overlay(&self);
    /// Adds the editor's own items, such as its indentation, to the status bar `stack`.
    fn status_items(&self, stack: &NSStackView);
    /// Shows `hints` as the editor's inlay hints; those at offsets outside `kept` stay when `kept` is given.
    fn set_inlay_hints(&self, hints: Vec<Hint>, kept: Option<Range<usize>>);
    fn clear_inlay_hints(&self);
    /// Shows `lines` as the editor's code lenses, each above its line, in place of the ones it had (E372).
    fn set_code_lenses(&self, lines: Vec<LensLine>);
    /// The debugger's hover integration, independent of language server state.
    fn debugger(&self) -> &dyn Debugger;
}

/// Debugger values shown on hover, even when no language server serves the document.
pub trait Debugger {
    /// Whether execution stopped in this editor's file.
    fn is_paused(&self) -> bool;
    /// Shows the value at UTF-16 offset `index`; whether a value was shown.
    fn hover(&self, index: usize) -> bool;
}

/// The marker of the main thread, on which every editor lives.
pub(crate) fn marker(editor: &dyn Editor) -> objc2::MainThreadMarker {
    let view: &NSTextView = editor;
    objc2::MainThreadOnly::mtm(view)
}

/// The crate's state in the running app, as the editor `view` holds it.
pub(crate) fn state_of(view: &dyn Editor) -> Rc<crate::state::State> {
    view.lsp().borrow().shared.clone()
}

/// A symbol as the menu of the file's symbols lists it.
pub struct SymbolRow {
    /// How many symbols it is inside.
    pub depth: usize,
    pub kind: SymbolKind,
    pub name: String,
    /// The UTF-16 offset of its name, where choosing it goes.
    pub offset: usize,
}

/// An inlay hint as the editor shows it.
pub struct Hint {
    /// The UTF-16 offset it belongs to.
    pub at: usize,
    pub text: String,
    pub tooltip: Option<String>,
    /// Room for a space before it, as the server asks.
    pub pad_left: bool,
    /// Room for a space after it, as the server asks.
    pub pad_right: bool,
    /// Where a click on it goes: a file and a range in it.
    pub target: Option<(PathBuf, ide_lsp::lsp_types::Range)>,
}

/// The code lenses above one line, as the editor shows them (E372).
pub struct LensLine {
    /// The line, from 0.
    pub line: usize,
    pub parts: Vec<LensPart>,
}

/// One lens: its title and what a click on it runs; without a command it only says something.
pub struct LensPart {
    pub title: String,
    pub run: Option<std::rc::Rc<dyn Fn()>>,
}
