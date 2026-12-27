//! Language servers for the editors of a window (E10): started only in folders the user trusts (E22), or restricted to
//! the servers of the app's tools folder in a remote workspace's copy (E213), through the supervisor with the login
//! shell's environment (E23), and told about every edit without making typing wait (E25).
//! Opening a file in a trusted folder installs what its language lacks without asking, unless the user switched that off
//! (E545); elsewhere the editor's status bar offers it. The crate reaches an editor only through its `Editor` trait and the app through its `Host` (E144).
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
//!
//! The modules form layers without a cycle, each knowing only those below it:
//!
//! 1. Without an editor: `keys`, `chosen`, `license`, `published` and `lease`; for installed extensions `catalog`, which
//!    languages and servers they bring, and `consent`, the rights they wait for; and in `held` the state each part keeps.
//! 2. `state`, which puts that state together for the app and for one editor; `editor`, the editor as this crate
//!    reaches it; `host`, the app; `languages`, the language of a file; `engine`, the extensions at work, and `packaged`,
//!    which finds their servers.
//! 3. `servers`, which finds the running servers of an editor, `formatter`, which tells what formats it, `standing`, what
//!    the status bar says about a server or a tool, and `status`, the bar.
//! 4. The parts, such as `checks`, `edits`, `hover`, `navigate`, `actions`, `decorate`, `snippets`, `complete`, `inlay` and
//!    `formatting`, each functions over an editor and its servers.
//! 5. `running`, which starts and ends servers and tells a `Follow` of them, and `project_symbols`, which starts its own;
//!    `asking`, the dialog for an extension's rights, and `bridge`, which carries a server's questions to TypeScript's.
//! 6. `agent_tools`, which starts servers for the agents and asks them; `refreshing`; `install`; `events`, which hands what the servers report to the parts; `lifecycle`; `asked`, what the user
//!    clicks; `following`, which has open editors follow a changed choice; `packages`, which takes the installed extensions; and here what the
//!    editor calls.

mod actions;
mod agent;
mod agent_tools;
mod asked;
mod asking;
mod bridge;
mod build_tags;
mod catalog;
mod checks;
mod chosen;
mod colouring;
mod complete;
mod consent;
mod decorate;
pub mod editor;
mod edits;
mod engine;
mod events;
mod file_rename;
mod following;
mod formatter;
mod formatting;
mod held;
mod hierarchy;
pub mod host;
mod hover;
pub mod inlay;
mod install;
mod joint;
mod kept;
pub mod keys;
mod languages;
mod lease;
pub mod lens;
mod license;
mod lifecycle;
mod markdown;
mod navigate;
mod occurrences;
mod outline;
mod packaged;
mod packages;
mod prettier;
#[cfg(feature = "selftest")]
pub mod probe;
mod project_symbols;
mod published;
mod refreshing;
mod rename;
mod reported;
mod running;
#[cfg(feature = "selftest")]
mod selftest_probe;
mod servers;
mod signature;
mod snippets;
mod standing;
mod state;
pub mod status;

use std::path::Path;

use ide_ui_common::util::main_soon;
use objc2::sel;

use editor::{Editor, state_of};
use languages::registry;
use servers::{main_servers, server_of};

pub use actions::{Kind as ActionKind, bulb_line, place_bulb};
pub use agent::{agent_diagnostics, on_published, published_below};
pub use agent_tools::agent_language;
pub use asked::{cancel_tool, install_tool, remove_tool, status_action, tool_standing};
pub use colouring::{Colouring, PackageColours, ReadyGrammar, package_colours};
pub use decorate::{follow_squiggles, line_marks, line_messages, paint, paint_due, paint_tokens};
pub use editor::SymbolRow;
pub use edits::apply_text_edits;
pub use file_rename::{Done as RenameDone, Rename, rename_following};
pub use following::{choices_changed, clear_intelephense_key, intelephense_key_kept, set_intelephense_key};
pub use held::marks::{Severity, follow};
pub use held::packaged::ColourKey;
pub use held::symbols::{FoundSymbol, SymbolAnswer};
pub use held::tokens::Painted;
pub use hierarchy::{call_hierarchy, kind_symbol, type_hierarchy};
pub use host::{
    AppearanceHost, CopyHost, Direction, EditorsHost, FormatThere, Hierarchy, HierarchyKind, Host, LicenseDialog,
    install,
};
pub use hover::{dismiss as dismiss_hover, hover_at_cursor, hover_rest, mouse_moved, rect_of, show as show_hover};
pub use ide_secrets::SecretStore;
pub use ide_ui_common::text_view::{EditorSerial, new_serial, text_range};
pub use joint::held as undo_held;
pub use languages::LANGUAGE_SERVERS;
pub use lifecycle::{
    changed, closed, files_changed, opened, rescanned, saved, saved_unchecked, trust_changed, window_closed,
};
pub use navigate::{Goto, definition, go_to, jump_to, next_problem, open_at, references, symbols};
pub use outline::{
    parsed_differ as parsed_symbols_differ, scopes as symbol_scopes, take_parsed as take_parsed_symbols,
};
pub use packages::{
    DecidedRight, LanguageUse, PackagedLanguage, PackagedStanding, end_extension, ending_extensions, extension_rights,
    extension_trouble, packaged_languages, revoke_right, use_installed_packages, use_language,
};
pub use project_symbols::{end_symbol_search, open_symbol};
pub use refreshing::refresh;
pub use rename::{format, rename, save};
pub use reported::{Reported, show_reported};
pub use snippets::{edit_snippets, use_installed_snippets};
pub use standing::standing_text;
pub use state::{State as LspState, ViewState};

/// The semantic tokens of an editor's language server state that reach into `range`, by position.
pub fn painted(state: &ViewState, range: std::ops::Range<usize>) -> Vec<Painted> {
    decorate::painted_in(state, &range)
}

/// Searches the symbols of the window folder `folder` for `query`, those in the language of `active` first among
/// equal matches; `answer` hears what was found each time a server answers, on the main thread, until the next search
/// of the folder.
pub fn search_symbols(
    state: &LspState,
    folder: &Path,
    query: &str,
    active: Option<&Path>,
    answer: impl Fn(SymbolAnswer) + 'static,
) {
    project_symbols::search(state, folder, query, active, answer, &events::follower(state));
}

/// The settings this crate declares, for the app's registry of every setting.
pub const SETTINGS: &[ide_core::settings::Declared] = &[LANGUAGE_SERVERS.declared(), standing::DECLINED.declared()];

/// Looks off the main thread for the tools of every built-in language, as for a file in the home folder, and hands them
/// to `done` on the main thread; how the installation of each stands is told by [`tool_standing`].
pub fn tools_overview(done: impl FnOnce(Vec<ide_lsp::Row>) + Clone + Send + 'static) {
    let theirs = done.clone();
    let looked = ide_ui_common::util::spawn("lsp-overview", move || {
        let php = ide_core::settings::Settings::load_user().get(&keys::PHP_SERVER);
        let rows = registry().overview(&ide_core::paths::home(), &php);
        main_soon(move || theirs(rows));
    });
    if let Err(why) = looked {
        ide_ui_common::diag::report("listing the tools of the languages", why);
        done(Vec::new());
    }
}

/// The user changed their language servers: every editor goes to the server that serves its file now.
pub fn servers_changed() {
    languages::forget_custom_servers();
    for view in host::all_editors() {
        lifecycle::opened_in(&state_of(&*view), &*view);
    }
}

/// Whether the menu command `action` can run in `view`: the code commands but completion need a running server, the
/// problem commands problems; `None` for every other command.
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
        let servers = main_servers(&state, view);
        let offers = |capability, method| servers.iter().any(|(server, _)| server.offers(capability, method));
        return Some(if action == sel!(ideFormat:) {
            let formats = offers("documentFormattingProvider", "textDocument/formatting");
            (!servers.is_empty() && prettier::may_format(formats, view.document().path()))
                || rename::companion_formats(&state, view)
        } else if action == sel!(ideRename:) {
            offers("renameProvider", "textDocument/rename")
        } else {
            // Snippets are there without a server.
            (action == sel!(ideSymbols:) && view.has_parsed_symbols())
                || (action == sel!(ideComplete:) && view.isEditable())
                || !servers.is_empty()
        });
    }
    if let Some(offered) = navigate::offered(&state, view, action) {
        return Some(offered);
    }
    if let Some(offered) = actions::validate(&state, view, action).or_else(|| signature::validate(&state, view, action))
    {
        return Some(offered);
    }
    if action == sel!(ideEditSnippets:) {
        return Some(view.workspace_id().is_some());
    }
    if action == sel!(ideNextProblem:) || action == sel!(idePreviousProblem:) {
        return Some(!view.lsp().borrow().marks.is_empty());
    }
    None
}

/// Asks for completions at the cursor; false when no server serves the editor and no snippet fits, so the system's
/// completion runs.
pub fn complete(view: &dyn Editor) -> bool {
    let state = state_of(view);
    let served = server_of(&state, view).is_some();
    complete::complete(&state, view) || served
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
    occurrences::moved(view);
}

/// The cursor of `view` moved earlier, while its state was in use: the code actions and the marks of the symbol at the
/// cursor follow now.
pub fn actions_moved(view: &dyn Editor) {
    actions::moved(&state_of(view), view);
    occurrences::moved(view);
}

/// Lists the code actions of `kind` at the cursor of `view` in a menu there.
pub fn code_actions(view: &dyn Editor, kind: ActionKind) {
    actions::open(&state_of(view), view, kind);
}

/// Shows the signature of the call around the cursor of `view`.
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

/// Shows `failures`, lines from 1 with their messages, as errors in `view` from `source`, beside the servers' own
/// diagnostics; the Tests panel marks failed tests in the editor this way.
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
