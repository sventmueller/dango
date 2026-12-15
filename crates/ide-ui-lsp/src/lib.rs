//! Language servers for the editors of a window (E10): started only in folders the user trusts (E22), or restricted to
//! the servers of the app's tools folder in a remote workspace's copy (E213), through the supervisor with the login
//! shell's environment (E23), and told about every edit without making typing wait (E25).
//! A missing server is offered for installation in the editor's status bar, never installed silently. The crate
//! reaches an editor only through its `Editor` trait and the app through its `Host` (E144).
//!
//! A diagnostic's range follows the edits made before the server speaks again:
//!
//! ```
//! use ide_document::{Document, Edit};
//!
//! let mut document = Document::untitled("let a = b;");
//! let change = document.apply(Edit { range_utf16: 0..0, text: "// x\n".into() }).unwrap();
//! let mut range = 8..9;
//! assert!(ide_ui_lsp::follow(&mut range, &change));
//! assert_eq!(range, 13..14);
//! ```

mod actions;
mod agent;
mod build_tags;
use ide_lsp::workspace_edit as apply;
mod complete;
mod decorate;
pub mod editor;
mod edits;
mod events;
mod formatting;
mod hierarchy;
pub mod host;
mod hover;
pub mod inlay;
mod install;
mod joint;
pub use joint::held as undo_held;
mod kept;
mod lease;
mod lifecycle;
pub use lifecycle::{changed, closed, files_changed, opened, rescanned, saved, trust_changed, window_closed};
use lifecycle::{end_later, find, refresh_slot, slot_at, views_of};
mod markdown;
mod navigate;
mod outline;
mod prettier;
pub use outline::{
    parsed_differ as parsed_symbols_differ, scopes as symbol_scopes, take_parsed as take_parsed_symbols,
};
pub use prettier::FormatThere;
#[cfg(feature = "selftest")]
pub use status::note_of as status_note;
mod project_symbols;
mod reported;
pub use reported::{Reported, show_reported};
mod rename;
mod signature;
pub mod status;
use ide_lsp::offsets as text;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ide_core::settings::{Key, Settings};
use ide_document::Revision;
use ide_lsp::lsp_types::{Diagnostic, MessageType, Uri, WorkDoneProgress};
use ide_lsp::{Cancel, CustomServer, Language, NotFound, Refresh, Registry, Server, Status, uri};
use ide_process::Supervisor;
use objc2::sel;
use splat_i18n::tf;

use editor::Editor;
use ide_ui_common::util::main_soon;

pub use actions::{Kind as ActionKind, bulb_line, place_bulb};
pub(crate) use agent::AgentDiagnostics;
pub use agent::agent_diagnostics;
pub use decorate::{
    Painted, Severity, follow, follow_squiggles, line_marks, line_messages, paint, paint_due, paint_tokens,
};
pub use host::{AppearanceHost, CopyHost, EditorsHost, Host, State as LspState, install};
pub use ide_ui_common::text_view::{EditorSerial, new_serial, text_range};

/// The semantic tokens of an editor's language server state that reach into `range`, by position.
pub fn painted(state: &ViewState, range: std::ops::Range<usize>) -> Vec<Painted> {
    decorate::painted_in(state, &range)
}
pub use hierarchy::{Direction, Hierarchy, HierarchyKind, call_hierarchy, kind_symbol, type_hierarchy};
pub use hover::{dismiss as dismiss_hover, hover_at_cursor, hover_rest, mouse_moved, rect_of, show as show_hover};
pub use navigate::{Goto, SymbolRow, definition, go_to, jump_to, next_problem, open_at, references, symbols};
pub use project_symbols::{FoundSymbol, SymbolAnswer, end_symbol_search, open_symbol, search_symbols};
pub use rename::{format, rename, save};
pub(crate) use {
    actions::CodeActions, complete::Completion, formatting::Formatting, navigate::LocationSheets,
    project_symbols::Leases, signature::ShownSignature,
};

/// How long typing must pause before semantic tokens and pulled diagnostics are asked for again.
const REFRESH_DELAY: f64 = 0.4;

/// The settings this crate declares, for the app's registry of every setting.
pub const SETTINGS: &[ide_core::settings::Declared] = &[LANGUAGE_SERVERS.declared(), install::DECLINED.declared()];

/// The language servers the user set up, which take their files from the built-in ones.
pub const LANGUAGE_SERVERS: Key<Vec<CustomServer>> =
    Key::user("languageServers", ide_core::settings::Sharing::PerMac, Vec::new);

/// The protocol's error for an answer the server dropped because the document changed meanwhile; asking again helps.
const CONTENT_MODIFIED: i64 = -32801;

/// What the language server side knows about one editor.
#[derive(Default)]
pub struct ViewState {
    /// Tells editors apart in callbacks from other threads, which cannot hold a view.
    pub(crate) serial: EditorSerial,
    slot: Option<u64>,
    /// The second servers beside the main one (E140): their slots and the document's language id for them.
    companions: Vec<(u64, String)>,
    uri: Option<Uri>,
    marks: decorate::blocks::Blocks<decorate::Mark>,
    tokens: decorate::blocks::Blocks<decorate::Painted>,
    /// What edits since the last painting changed of the colours: the stretches to paint again, and whether the lines on
    /// screen need it as a whole, after scrolling.
    repaint: decorate::Repaint,
    snippet: Option<complete::Session>,
    status: Option<status::Bar>,
    hover: hover::State,
    squiggles: Option<objc2::rc::Weak<decorate::Squiggles>>,
    crumbs: decorate::blocks::Blocks<outline::Crumb>,
    /// Whether `crumbs` are the server's, which the editor's own parse then leaves alone (E233).
    server_crumbs: bool,
    actions: actions::State,
    /// `marks` by line for a revision of the document, until the marks change.
    line_marks: Option<(Revision, Rc<decorate::LineMarks>)>,
    /// Diagnostics being converted off the main thread.
    arriving: decorate::arriving::Arriving,
    /// A passing remark in the status bar, such as why a save went without formatting.
    note: Option<String>,
    /// The crate's state in the running app, handed to what the editor asks for (E143).
    shared: Rc<LspState>,
}

/// A server for one language and project root, or what keeps it from running.
enum State {
    Finding,
    Running(Server),
    Missing(NotFound),
    Installing(Cancel, String),
    Failed(String),
}

struct Slot {
    id: u64,
    language: Language,
    root: PathBuf,
    state: RefCell<State>,
    /// Work the server reports, such as indexing, by its token: its title and the text shown for it.
    progress: RefCell<BTreeMap<String, (String, String)>>,
    /// When the server last reported progress, for the self-test to tell when it settled.
    #[cfg(feature = "selftest")]
    progress_at: std::cell::Cell<Option<std::time::Instant>>,
    /// The last message the server asked to show.
    message: RefCell<Option<String>>,
    /// When editors and the project symbol search last let go of the slot.
    hold: Cell<lease::Hold>,
    /// Whether a look at the end of the slot is pending.
    timer: Cell<bool>,
}

/// The servers of one window's folder.
struct Workspace {
    root: PathBuf,
    slots: RefCell<Vec<Rc<Slot>>>,
}

thread_local! {
    static CUSTOM: RefCell<Option<Vec<Arc<CustomServer>>>> = const { RefCell::new(None) };
}

/// The language server workspaces of every window and the id the next one gets.
pub(crate) struct Workspaces {
    workspaces: RefCell<Vec<Rc<Workspace>>>,
    next_id: Cell<u64>,
}

impl Default for Workspaces {
    fn default() -> Self {
        Workspaces {
            workspaces: RefCell::new(Vec::new()),
            next_id: Cell::new(1),
        }
    }
}

static REGISTRY: OnceLock<Arc<Registry>> = OnceLock::new();

/// The language servers the user set up, read from the settings once and again after `servers_changed`.
fn custom_servers() -> Vec<Arc<CustomServer>> {
    CUSTOM.with(|cell| {
        cell.borrow_mut()
            .get_or_insert_with(|| {
                Settings::load_user()
                    .get(&LANGUAGE_SERVERS)
                    .into_iter()
                    .map(Arc::new)
                    .collect()
            })
            .clone()
    })
}

/// The language of `path` and the document's language id, the user's servers first.
fn language_of(path: &Path) -> Option<(Language, String)> {
    Language::detect(path, &custom_servers())
}

/// Looks off the main thread for the server of every built-in language, as for a file in the home folder, and hands
/// `done` each language's name with where its server is or what is missing, on the main thread.
pub fn survey(done: fn(Vec<(String, String)>)) {
    if let Err(why) = ide_ui_common::util::spawn("lsp-survey", move || {
        let registry = registry();
        let home = ide_core::paths::home();
        let found: Vec<(Language, Result<PathBuf, NotFound>)> = ide_lsp::BUILT_IN
            .iter()
            .map(|language| {
                let found = registry.find(language, &home, &home).map(|launch| launch.program);
                (language.clone(), found)
            })
            .collect();
        main_soon(move || {
            let lines = found
                .into_iter()
                .map(|(language, found)| (language.name().to_string(), survey_text(found)))
                .collect();
            done(lines);
        });
    }) {
        done(
            ide_lsp::BUILT_IN
                .iter()
                .map(|l| (l.name().to_string(), why.0.clone()))
                .collect(),
        );
    }
}

fn survey_text(found: Result<PathBuf, NotFound>) -> String {
    match found {
        Ok(program) => ide_ui_common::panel::display_path(&program),
        Err(missing) if missing.install.is_some() && missing.missing.is_none() => {
            tf("{} fehlt – im Editor installierbar", &[&missing.program])
        }
        Err(missing) => missing_text(&missing).0,
    }
}

/// The user changed their language servers: every editor goes to the server that serves its file now.
pub fn servers_changed() {
    CUSTOM.with(|cell| cell.borrow_mut().take());
    for view in host::all_editors() {
        lifecycle::opened_in(&state_of(&*view), &*view);
    }
}

/// An id that no slot, editor or request of `state` had before.
pub(crate) fn next_id(state: &LspState) -> u64 {
    let next = &state.lsp_workspaces.next_id;
    let id = next.get();
    next.set(id + 1);
    id
}

impl ViewState {
    /// The state of the new editor `serial`.
    pub fn new(serial: EditorSerial) -> ViewState {
        ViewState {
            serial,
            shared: host::state(),
            ..ViewState::default()
        }
    }
}

/// The crate's state in the running app, as the editor `view` holds it.
pub(crate) fn state_of(view: &dyn Editor) -> Rc<LspState> {
    view.lsp().borrow().shared.clone()
}

/// Whether the menu command `action` can run in `view`: the code commands need a running server, the problem
/// commands problems; `None` for every other command.
pub fn validate(view: &dyn Editor, action: Option<objc2::runtime::Sel>) -> Option<bool> {
    let action = action?;
    let code = [
        sel!(ideComplete:),
        sel!(ideHover:),
        sel!(ideDefinition:),
        sel!(ideReferences:),
        sel!(ideSymbols:),
        sel!(ideRename:),
        sel!(ideFormat:),
    ];
    let state = state_of(view);
    if code.contains(&action) {
        let server = server_of(&state, view);
        let offers = |capability, method| server.as_ref().is_some_and(|(s, _)| s.offers(capability, method));
        return Some(if action == sel!(ideFormat:) {
            let formats = offers("documentFormattingProvider", "textDocument/formatting");
            server.is_some() && prettier::may_format(formats, view.document().path())
        } else if action == sel!(ideRename:) {
            offers("renameProvider", "textDocument/rename")
        } else {
            (action == sel!(ideSymbols:) && view.has_parsed_symbols()) || server.is_some()
        });
    }
    if let Some(offered) = navigate::offered(&state, view, action) {
        return Some(offered);
    }
    if let Some(offered) = actions::validate(&state, view, action).or_else(|| signature::validate(&state, view, action))
    {
        return Some(offered);
    }
    if action == sel!(ideNextProblem:) || action == sel!(idePreviousProblem:) {
        return Some(!view.lsp().borrow().marks.is_empty());
    }
    None
}

/// Asks for completions at the cursor; false when no server serves the editor, so the system's completion runs.
pub fn complete(view: &dyn Editor) -> bool {
    let state = state_of(view);
    if server_of(&state, view).is_none() {
        return false;
    }
    complete::complete(&state, view);
    true
}

/// Text was typed into `view`: the completion list follows it.
pub fn typed(view: &dyn Editor, text: &objc2::runtime::AnyObject) {
    let typed = if let Some(s) = text.downcast_ref::<objc2_foundation::NSString>() {
        s.to_string()
    } else if let Some(s) = text.downcast_ref::<objc2_foundation::NSAttributedString>() {
        s.string().to_string()
    } else {
        return;
    };
    hover::dismiss(view);
    let state = state_of(view);
    complete::typed(&state, view, &typed);
    signature::typed(&state, view, &typed);
}

/// A command of the keyboard reached `view`; whether the completion list, a snippet or the signature window took it.
pub fn command(view: &dyn Editor, command: objc2::runtime::Sel) -> bool {
    let state = state_of(view);
    complete::command(&state.completion, view, command) || signature::command(&state.signature_help, view, command)
}

/// After a command the editor ran itself, such as deleting backwards: the completion list follows or closes.
pub fn after_command(view: &dyn Editor, command: objc2::runtime::Sel) {
    complete::after_command(&state_of(view).completion, view, command);
}

/// The cursor moved: the breadcrumbs, the code actions and the signature window follow.
pub fn selection_moved(view: &dyn Editor) {
    outline::selection_moved(view);
    let state = state_of(view);
    complete::moved(&state.completion, view);
    actions::moved(&state, view);
    signature::moved(&state, view);
}

/// The cursor of `view` moved earlier, while its state was in use: the code actions follow now.
pub fn actions_moved(view: &dyn Editor) {
    actions::moved(&state_of(view), view);
}

/// Lists the code actions of `kind` at the cursor of `view` in a menu there (E82).
pub fn code_actions(view: &dyn Editor, kind: ActionKind) {
    actions::open(&state_of(view), view, kind);
}

/// Shows the signature of the call around the cursor of `view` (E84).
pub fn signature_help(view: &dyn Editor) {
    signature::show(&state_of(view), view);
}

/// A click with ⌘ goes to the definition of what it hit; whether it was one.
pub fn command_click(view: &dyn Editor, event: &objc2_app_kit::NSEvent) -> bool {
    use objc2_app_kit::NSEventModifierFlags;
    let flags = event.modifierFlags() & NSEventModifierFlags::DeviceIndependentFlagsMask;
    if flags != NSEventModifierFlags::Command {
        return false;
    }
    let state = state_of(view);
    if server_of(&state, view).is_none() {
        return false;
    }
    let point = view.convertPoint_fromView(event.locationInWindow(), None);
    let index = view.characterIndexForInsertionAtPoint(point);
    view.setSelectedRange(objc2_foundation::NSRange::new(index, 0));
    navigate::definition_at(&state, view, index);
    true
}

/// Puts the diagnostics' overlay over the new editor `view`.
pub fn attach(view: &dyn Editor) {
    decorate::Squiggles::attach(view);
}

/// `view` shows other lines: the server's decorations are painted again for them, popovers go and the hints of the
/// lines that came into view are asked for.
pub fn scrolled(view: &dyn Editor) {
    let busy = {
        let state = view.lsp().borrow();
        !state.marks.is_empty() || !state.tokens.is_empty()
    };
    if busy {
        view.lsp().borrow_mut().repaint.screen = true;
        view.later(sel!(ideDecorate), 0.05);
    }
    hover::dismiss(view);
    signature::dismiss_for(&state_of(view).signature_help, view);
    inlay::scrolled(view);
    view.follow_overlay();
}

/// The registry, built once the login shell's environment is known; blocks until then, so only off the main thread.
fn registry() -> Arc<Registry> {
    REGISTRY
        .get_or_init(|| {
            let environment = ide_ui_common::workspace_host::environment(Duration::from_secs(20));
            Arc::new(Registry::new(Supervisor::global(), environment))
        })
        .clone()
}

/// The servers of the window folder `root` in `state`, if it has any.
fn workspace(state: &LspState, root: &Path) -> Option<Rc<Workspace>> {
    state
        .lsp_workspaces
        .workspaces
        .borrow()
        .iter()
        .find(|w| w.root == root)
        .cloned()
}

/// The servers of the window folder `root` in `state`, made empty when it has none yet.
fn workspace_or_new(state: &LspState, root: &Path) -> Rc<Workspace> {
    let mut all = state.lsp_workspaces.workspaces.borrow_mut();
    if let Some(existing) = all.iter().find(|w| w.root == root) {
        return existing.clone();
    }
    let created = Rc::new(Workspace {
        root: root.to_path_buf(),
        slots: RefCell::new(vec![]),
    });
    all.push(created.clone());
    created
}

/// The slot `id` of the window folder `root` in `state`, while it is there.
fn slot(state: &LspState, root: &Path, id: u64) -> Option<Rc<Slot>> {
    workspace(state, root)?
        .slots
        .borrow()
        .iter()
        .find(|s| s.id == id)
        .cloned()
}

/// The window folder of `view`, if servers may start for it: the user trusts it, or it is a remote workspace's copy,
/// whose servers run restricted (E213).
fn serving_root(view: &dyn Editor) -> Option<PathBuf> {
    let root = view.project_root()?;
    serves(&root).then_some(root)
}

/// Whether servers may start for the window folder `folder`, as `serving_root` says.
fn serves(folder: &Path) -> bool {
    crate::host::is_trusted(folder) || crate::host::copy_of(folder).is_some()
}

/// The slot `view` belongs to and the running server in it.
fn server_of(state: &LspState, view: &dyn Editor) -> Option<(Server, Uri)> {
    let root = view.project_root()?;
    let (id, uri) = {
        let view_state = view.lsp().borrow();
        (view_state.slot?, view_state.uri.clone()?)
    };
    let slot = slot(state, &root, id)?;
    let running = slot.state.borrow();
    match &*running {
        State::Running(server) => Some((server.clone(), uri)),
        _ => None,
    }
}

/// The running servers of `view`, the main one first, each with its slot's id (E140).
fn servers_of(state: &LspState, view: &dyn Editor) -> Vec<(u64, Server, Uri)> {
    let Some(root) = view.project_root() else {
        return Vec::new();
    };
    let (ids, uri) = {
        let view_state = view.lsp().borrow();
        let ids: Vec<u64> = view_state
            .slot
            .into_iter()
            .chain(view_state.companions.iter().map(|(id, _)| *id))
            .collect();
        (ids, view_state.uri.clone())
    };
    let Some(uri) = uri else { return Vec::new() };
    ids.into_iter()
        .filter_map(|id| {
            let slot = slot(state, &root, id)?;
            let running = slot.state.borrow();
            match &*running {
                State::Running(server) => Some((id, server.clone(), uri.clone())),
                _ => None,
            }
        })
        .collect()
}

/// The running server of slot `id` for `view`, main or second.
fn server_by_id(state: &LspState, view: &dyn Editor, id: u64) -> Option<(Server, Uri)> {
    servers_of(state, view)
        .into_iter()
        .find(|(slot, _, _)| *slot == id)
        .map(|(_, server, uri)| (server, uri))
}

fn version(view: &dyn Editor) -> i32 {
    i32::try_from(view.document().revision().get()).unwrap_or(i32::MAX)
}

/// Asks again, after a pause in typing, for what the server computes over the whole document.
pub fn refresh(view: &dyn Editor) {
    refresh_in(&state_of(view), view);
}

/// Asks again, as `refresh` does, with the crate's `state` at hand.
fn refresh_in(state: &LspState, view: &dyn Editor) {
    if let Some((server, uri)) = server_of(state, view) {
        outline::refresh(view, &server, &uri);
    }
    next(view, |view| {
        let state = state_of(view);
        if server_of(&state, view).is_some() {
            inlay::request_in(&state, view);
        }
        next(view, |view| {
            if let Some((server, uri)) = server_of(&state_of(view), view) {
                semantic_tokens(view, &server, &uri);
            }
            next(view, |view| {
                pull_diagnostics(&state_of(view), view, view.lsp().borrow().serial)
            });
        });
    });
}

/// Runs `step` for `view` on a later turn of the run loop while its text stays as it is, so that the questions after
/// a pause in typing each take a turn of their own instead of holding up the next keystroke together.
fn next(view: &dyn Editor, step: fn(&dyn Editor)) {
    let serial = view.lsp().borrow().serial;
    let revision = view.document().revision();
    main_soon(move || {
        if let Some(view) = host::find_editor(serial)
            && view.document().revision() == revision
        {
            step(&*view);
        }
    });
}

/// Asks the main server for the colours of the whole document.
fn semantic_tokens(view: &dyn Editor, server: &Server, uri: &Uri) {
    let serial = view.lsp().borrow().serial;
    let revision = view.document().revision();
    let text = view.document().text().clone();
    let lexed = view.document().language().is_some();
    let _ = server.semantic_tokens(uri, move |answer| match answer {
        Ok(tokens) => {
            let decoding = ide_core::lane::WORK.ask(
                move || decorate::painted(&text, &tokens, lexed),
                move |painted| main_soon(move || tokens_decoded(serial, revision, painted)),
            );
            if decoding.is_err() {
                main_soon(move || ask_again(serial));
            }
        }
        Err(ide_lsp::Error::Server { code, .. }) if code == CONTENT_MODIFIED => main_soon(move || ask_again(serial)),
        Err(_) => {}
    });
}

/// The server's colours for revision `revision` of the editor `serial` are decoded, or `None` after a panic.
fn tokens_decoded(serial: EditorSerial, revision: ide_document::Revision, painted: Option<Vec<decorate::Painted>>) {
    let Some(view) = host::find_editor(serial) else {
        return;
    };
    match painted {
        Some(painted) if view.document().revision() == revision => decorate::set_tokens(&*view, painted),
        Some(_) => {}
        None => ide_ui_common::diag::report("decoding a language server's colours", "the decoding panicked"),
    }
}

/// Asks the servers of the editor `serial` again after a pause.
fn ask_again(serial: EditorSerial) {
    if let Some(view) = host::find_editor(serial) {
        view.later(sel!(ideLspRefresh), REFRESH_DELAY);
    }
}

/// Asks every server of `view` that offers pulled diagnostics for them (E140); ESLint sends no others (E132).
fn pull_diagnostics(state: &LspState, view: &dyn Editor, serial: EditorSerial) {
    for (source, server, uri) in servers_of(state, view) {
        if !server.offers("diagnosticProvider", "textDocument/diagnostic") {
            continue;
        }
        let _ = server.pull_diagnostics(&uri, move |answer| {
            if let Ok(diagnostics) = answer {
                main_soon(move || {
                    if let Some(view) = host::find_editor(serial) {
                        decorate::arriving::arrived(&*view, source, diagnostics.into());
                    }
                });
            }
        });
    }
}

/// A server's progress as the status bar shows it; the share only once, also when the server already wrote it.
fn progress_text(title: &str, message: Option<&str>, percentage: Option<u32>) -> String {
    let mut text = title.to_string();
    if let Some(message) = message.filter(|m| !m.is_empty()) {
        text.push_str(" – ");
        text.push_str(message);
    }
    if let Some(percentage) = percentage {
        let written = [format!("{percentage}%"), format!("{percentage} %")]
            .iter()
            .any(|share| text.contains(share.as_str()));
        if !written {
            text.push_str(&format!(" ({percentage} %)"));
        }
    }
    text
}

/// Counts of the problems `view` shows, errors first, or `None` when no server watches its document.
pub(crate) fn problem_counts(state: &LspState, view: &dyn Editor) -> Option<(usize, usize)> {
    server_of(state, view)?;
    let view_state = view.lsp().borrow();
    let errors = view_state
        .marks
        .iter()
        .filter(|m| m.item.severity == Severity::Error)
        .count();
    let warnings = view_state
        .marks
        .iter()
        .filter(|m| m.item.severity == Severity::Warning)
        .count();
    Some((errors, warnings))
}

pub use edits::apply_text_edits;
use install::missing_text;
pub(crate) use install::server_status;
pub use install::status_action;
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;

/// Shows `failures`, lines from 1 with their messages, as errors in `view` from `source`, beside the servers' own
/// diagnostics; the Tests panel marks failed tests in the editor this way (E111).
pub fn show_failures(view: &dyn Editor, source: u64, failures: &[(u32, String)]) {
    use ide_lsp::lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};
    let diagnostics: Vec<Diagnostic> = failures
        .iter()
        .map(|(line, message)| {
            let line = line.saturating_sub(1);
            Diagnostic {
                range: Range::new(Position::new(line, 0), Position::new(line, u32::MAX)),
                severity: Some(DiagnosticSeverity::ERROR),
                source: Some("test".into()),
                message: message.clone(),
                ..Diagnostic::default()
            }
        })
        .collect();
    decorate::set_diagnostics_from(view, source, &diagnostics);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_server_is_offered_for_installation_unless_its_tool_is_missing_too() {
        let missing = |missing| NotFound {
            language: Language::Rust,
            program: "rust-analyzer".into(),
            install: Some(ide_lsp::Install::RustAnalyzer),
            missing,
            hint: None,
            in_copy: false,
        };
        let (text, action) = missing_text(&missing(None));
        assert_eq!(action, status::Action::Install);
        assert!(text.contains("rust-analyzer"));
        let (text, action) = missing_text(&missing(Some("go")));
        assert_eq!(action, status::Action::None, "nothing to offer without go");
        assert!(text.contains("go"));
    }

    #[test]
    fn a_server_the_app_cannot_install_names_how_to_get_it() {
        let missing = NotFound {
            language: Language::Lua,
            program: "lua-language-server".into(),
            install: None,
            missing: None,
            hint: Some("brew install lua-language-server"),
            in_copy: false,
        };
        let (text, action) = missing_text(&missing);
        assert_eq!(action, status::Action::None);
        assert!(text.contains("brew install lua-language-server"), "{text}");
        let custom = NotFound { hint: None, ..missing };
        assert!(missing_text(&custom).0.contains("lua-language-server"));
    }

    #[test]
    fn a_server_that_does_not_run_on_a_remote_copy_says_so_without_offering_anything() {
        let off = NotFound {
            language: Language::Python,
            program: "basedpyright-langserver".into(),
            install: Some(ide_lsp::Install::Npm {
                package: "basedpyright",
                program: "basedpyright-langserver",
            }),
            missing: None,
            hint: None,
            in_copy: true,
        };
        let (text, action) = missing_text(&off);
        assert_eq!(action, status::Action::None);
        assert!(text.contains("Python") && !text.contains("basedpyright"), "{text}");
    }

    #[test]
    fn progress_reads_as_title_message_and_share() {
        assert_eq!(
            progress_text("Indexing", Some("3/10"), Some(30)),
            "Indexing – 3/10 (30 %)"
        );
        assert_eq!(progress_text("Fetching", Some(""), None), "Fetching");
        assert_eq!(
            progress_text("Indexing", Some("4/21 (core) 19%"), Some(19)),
            "Indexing – 4/21 (core) 19%"
        );
        assert_eq!(progress_text("Loading 40 %", None, Some(40)), "Loading 40 %");
    }
}
