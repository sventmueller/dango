//! What the language servers report: diagnostics, progress, messages and requests of their own, by slot.

use super::*;
use ide_lsp::Event;

/// `event_arrived`, where a set of diagnostics waits while the user gives input and a newer set of the same document
/// replaces it before it shows, as the server's newest set is the whole truth for the document (E331).
pub(super) fn deliver(folder: PathBuf, id: u64, event: Event) {
    let Event::Diagnostics { uri, .. } = &event else {
        return event_arrived(&folder, id, event);
    };
    let key = ide_ui_common::defer::Key::Diagnostics {
        folder: folder.clone(),
        slot: id,
        uri: uri.as_str().to_string(),
    };
    host::defer(key, Box::new(move || event_arrived(&folder, id, event)));
}

/// What the server of slot `id` of the window of `folder` reported, taken in on the main thread.
pub(super) fn event_arrived(folder: &Path, id: u64, event: Event) {
    let state = host::state();
    let Some(slot) = slot(&state, folder, id) else { return };
    match event {
        Event::Diagnostics { uri, diagnostics, .. } => {
            diagnostics_arrived(&state, folder, id, &uri, diagnostics.into())
        }
        #[cfg(feature = "selftest")]
        Event::Log { message, .. } if std::env::var_os("IDE_SELFTEST_SERVER_LOG").is_some() => {
            eprintln!("server log [{}]: {message}", slot.language.name());
        }
        Event::Notice { method, .. } => {
            let text = notice_text(&slot.language, &method);
            ide_ui_common::diag::report("language server notice", &method);
            *slot.message.borrow_mut() = Some(text);
            for view in views_of(folder, id) {
                status::refresh_in(&state, &*view);
            }
        }
        Event::Status(Status::Running) => {
            for view in views_of(folder, id) {
                refresh_in(&state, &*view);
            }
        }
        Event::Progress { token, progress } => {
            let token = match token {
                ide_lsp::lsp_types::NumberOrString::Number(n) => n.to_string(),
                ide_lsp::lsp_types::NumberOrString::String(s) => s,
            };
            #[cfg(feature = "selftest")]
            slot.progress_at.set(Some(std::time::Instant::now()));
            let mut all = slot.progress.borrow_mut();
            match progress {
                WorkDoneProgress::Begin(begin) => {
                    let text = progress_text(&begin.title, begin.message.as_deref(), begin.percentage);
                    all.insert(token, (begin.title, text));
                }
                WorkDoneProgress::Report(report) => {
                    let title = all.get(&token).map(|(title, _)| title.clone()).unwrap_or_default();
                    let text = progress_text(&title, report.message.as_deref(), report.percentage);
                    all.insert(token, (title, text));
                }
                WorkDoneProgress::End(_) => {
                    all.remove(&token);
                }
            }
        }
        Event::Message { level, message } => {
            if level == MessageType::ERROR || level == MessageType::WARNING {
                *slot.message.borrow_mut() = Some(message.clone());
            }
            ide_ui_common::diag::report("language server", message);
        }
        Event::Crashed { stderr, restarting, .. } => {
            let tail: String = stderr.lines().rev().take(5).collect::<Vec<_>>().join(" | ");
            ide_ui_common::diag::report("language server crashed", format!("restarting: {restarting}; {tail}"));
        }
        Event::Refresh(kind) => refreshed(&state, folder, id, kind),
        Event::ApplyEdit { edit, reply, .. } => edits::apply_workspace_edit(&state, folder, &edit, move |applied| {
            reply.send(ide_lsp::lsp_types::ApplyWorkspaceEditResponse {
                applied: applied.is_ok(),
                failed_change: applied
                    .as_ref()
                    .err()
                    .and_then(|f| f.index)
                    .and_then(|i| u32::try_from(i).ok()),
                failure_reason: applied.as_ref().err().map(|f| f.message.clone()),
            });
            if let Err(failure) = applied {
                actions::failed(failure.message);
            }
        }),
        Event::MessageRequest {
            message,
            actions,
            reply,
            ..
        } => edits::ask(folder, &message, actions, reply),
        Event::ShowDocument {
            uri, selection, reply, ..
        } => {
            let shown = uri::to_path(&uri).is_some_and(|path| navigate::show(folder, &path, selection));
            reply.send(ide_lsp::lsp_types::ShowDocumentResult { success: shown });
        }
        Event::Status(_) | Event::Log { .. } | Event::CapabilitiesChanged => {}
    }
    refresh_slot(&state, folder, id);
}

/// The server of slot `id` of the window of `folder` asked to have `kind` asked for again.
fn refreshed(state: &LspState, folder: &Path, id: u64, kind: Refresh) {
    for view in views_of(folder, id) {
        match kind {
            Refresh::SemanticTokens | Refresh::Diagnostics => refresh_in(state, &*view),
            Refresh::InlayHints => {
                inlay::forget(&state.inlay_requests, &*view);
                inlay::request_in(state, &*view);
            }
            Refresh::CodeLenses => lens::request_in(state, &*view),
            Refresh::FoldingRanges => {}
        }
    }
}

/// The server of slot `source` of the window of `folder` published `diagnostics` for `uri`: the own agent keeps them in
/// `state`, and the editors of the file show them.
fn diagnostics_arrived(
    state: &LspState,
    folder: &Path,
    source: u64,
    uri: &Uri,
    diagnostics: std::sync::Arc<[Diagnostic]>,
) {
    let _interval = ide_core::signpost::begin(ide_core::signpost::name!("diagnostics"));
    let Some(path) = uri::to_path(uri) else { return };
    state.lsp_diagnostics.publish_soon(&path, source, diagnostics.clone());
    for view in super::host::all_editors() {
        if view.document().path() == Some(&path) && view.project_root().as_deref() == Some(folder) {
            decorate::arriving::arrived(&*view, source, diagnostics.clone());
        }
    }
}

/// What the status bar says for a server's own request `method`, such as ESLint missing in the project (E132).
fn notice_text(language: &Language, method: &str) -> String {
    match method {
        "eslint/noLibrary" => splat_i18n::t("ESLint im Projekt nicht installiert").to_string(),
        "eslint/noConfig" => splat_i18n::t("ESLint findet keine Konfiguration").to_string(),
        "eslint/probeFailed" => splat_i18n::t("ESLint konnte das Projekt nicht prüfen").to_string(),
        _ => tf("{}: {}", &[language.name(), method]),
    }
}
