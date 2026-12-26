//! Asking the servers of an editor again for what they compute over the whole document.

use std::path::Path;
use std::sync::Arc;

use ide_lsp::Server;
use ide_lsp::lsp_types::{Diagnostic, Uri};
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::util::main_soon;
use objc2::sel;

use crate::editor::{Editor, state_of};
use crate::servers::{CONTENT_MODIFIED, server_of, servers_of, views_of};
use crate::state::State as LspState;
use crate::{decorate, host, inlay, lens, outline, project_symbols, status};

/// How long typing must pause before semantic tokens and pulled diagnostics are asked for again.
pub(crate) const REFRESH_DELAY: f64 = 0.4;

/// The status bars of the editors of slot `id` in the window of `folder` follow it, and the symbol search there.
pub(crate) fn refresh_slot(state: &LspState, folder: &Path, id: u64) {
    for view in views_of(folder, id) {
        status::refresh_in(state, &*view);
    }
    project_symbols::pump(state, folder);
}

/// Asks again, after a pause in typing, for what the server computes over the whole document.
pub fn refresh(view: &dyn Editor) {
    refresh_in(&state_of(view), view);
}

/// Asks again, as `refresh` does, with the crate's `state` at hand.
pub(crate) fn refresh_in(state: &LspState, view: &dyn Editor) {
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
            lens::request(view);
            next(view, |view| {
                pull_diagnostics(&state_of(view), view, view.lsp().borrow().serial)
            });
        });
    });
}

/// The main server of `view` is gone: what it computed over the whole document goes with it.
pub(crate) fn withdraw(state: &LspState, view: &dyn Editor) {
    decorate::set_tokens(view, Vec::new());
    inlay::withdraw(&state.inlay_requests, view);
    lens::clear(view);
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
fn tokens_decoded(
    serial: EditorSerial,
    revision: ide_document::Revision,
    painted: Option<Vec<crate::held::tokens::Painted>>,
) {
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

/// Asks every server of `view` that offers pulled diagnostics for them; ESLint sends no others.
fn pull_diagnostics(state: &LspState, view: &dyn Editor, serial: EditorSerial) {
    let revision = view.document().revision();
    for (source, server, uri) in servers_of(state, view) {
        if !server.offers("diagnosticProvider", "textDocument/diagnostic") {
            continue;
        }
        let _ = server.pull_diagnostics(&uri, move |answer| {
            if let Ok(diagnostics) = answer {
                main_soon(move || {
                    if let Some(view) = host::find_editor(serial)
                        && view.document().revision() == revision
                        && servers_of(&state_of(&*view), &*view)
                            .iter()
                            .any(|(id, ..)| *id == source)
                    {
                        let diagnostics: Arc<[Diagnostic]> = diagnostics.into();
                        if let Some(path) = view.document().path() {
                            state_of(&*view)
                                .lsp_diagnostics
                                .publish_soon(path, source, diagnostics.clone());
                        }
                        decorate::arriving::arrived(&*view, source, diagnostics);
                    }
                });
            }
        });
    }
}
