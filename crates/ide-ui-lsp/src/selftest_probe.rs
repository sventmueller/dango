//! What the self-test reads from and does with the parts of `mod.rs`, kept out of its production code.

use std::path::Path;

use crate::{LspState, decorate, editor::Editor, edits::apply_kept, navigate};

pub use super::project_symbols::held as symbol_servers;

pub use super::asked::accepts_license;
pub use super::asking::ask_rights;

pub use super::actions::selftest as code_action_menu;

pub use super::complete::selftest as completion;

pub use super::edits::question as server_question;

pub use super::hover::shown_text as hover_text;

pub use super::occurrences::occurrences_shown;

mod hooks;

pub use hooks::{
    companion_running, install_companions, install_main, language_name, marks_of, quiet_for, server_program,
    server_running, server_settings, sourced_marks_of, token_count,
};

pub use super::rename::rename_to;

pub use super::signature::selftest as signatures;

pub use {
    navigate::choose_symbol, navigate::close_list, navigate::listed, navigate::searching, navigate::symbol_titles,
};

/// The id of the main slot of `view`, the source of its own diagnostics.
pub(crate) fn main_slot(view: &dyn Editor) -> u64 {
    view.lsp().borrow().slot.unwrap_or(0)
}

/// Shows `diagnostics` in `view` as if its server had sent them, for the self-test.
pub fn show_diagnostics(view: &dyn Editor, diagnostics: &[ide_lsp::lsp_types::Diagnostic]) {
    decorate::set_diagnostics(view, diagnostics);
}

/// Applies `edit` to the files under `folder` and to every open editor, as a server's workspace edit does, also in a
/// folder the user does not trust, where no server could ask for it.
pub fn apply_workspace_edit(
    state: &LspState,
    folder: &Path,
    edit: &ide_lsp::lsp_types::WorkspaceEdit,
    done: impl FnOnce(Result<(), ide_lsp::workspace_edit::Failure>) + Send + 'static,
) {
    apply_kept(state, folder, edit, false, None, move |applied, _| done(applied));
}

/// Applies `edit` as `apply_workspace_edit` does and takes it back at once, as after a rename that failed; `done` hears
/// whether all of it went back.
pub fn apply_and_take_back(
    state: &LspState,
    folder: &Path,
    edit: &ide_lsp::lsp_types::WorkspaceEdit,
    done: impl FnOnce(bool) + Send + 'static,
) {
    apply_kept(state, folder, edit, false, None, move |applied, joint| {
        match (applied, joint, objc2::MainThreadMarker::new()) {
            (Ok(()), Some(joint), Some(mtm)) => joint.take_back(mtm, move |back| done(back.is_ok())),
            _ => done(false),
        }
    });
}
