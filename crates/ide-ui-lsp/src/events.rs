//! What the language servers report: diagnostics, progress, messages and requests of their own, by slot.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_extensions::ExtensionId;
use ide_lsp::lsp_types::{
    ApplyWorkspaceEditResponse, Diagnostic, MessageType, NumberOrString, Uri, WorkDoneProgress, WorkspaceEdit,
};
use ide_lsp::{Event, Language, PackagedServer, Refresh, Reply, ServerConfig, Status, TSSERVER_REQUEST, uri};
use splat_i18n::tf;

use crate::editor::Editor;
use crate::held::packaged::Extra;
use crate::held::servers::{Absent, Follow, Follower, Settling, Slot, State};
use crate::refreshing::{refresh_in, refresh_slot, withdraw};
use crate::running::found_server;
use crate::servers::{slot, views_of};
use crate::state::Way;
use crate::{
    LspState, actions, asking, bridge, decorate, edits, host, inlay, install, lens, navigate, packaged, running, status,
};

/// Follows the servers that run.
struct Events(Way);

/// Hears of the servers of `state` that run.
pub(crate) fn follower(state: &LspState) -> Follower {
    Arc::new(Events(state.way()))
}

impl Follow for Events {
    fn reported(&self, folder: PathBuf, id: u64, event: Event) {
        deliver(&self.0, folder, id, event);
    }

    fn found(&self, folder: &Path, id: u64, found: Result<ServerConfig, Absent>) {
        self.0.with(|state| {
            let update = found.as_ref().ok().and_then(ServerConfig::update);
            let follower = follower(state);
            if found_server(state, folder, id, found, &follower) {
                install::found(state, folder, id, update, &follower);
                if slot(state, folder, id).is_some_and(|slot| !matches!(&*slot.state.borrow(), State::Running(_))) {
                    for view in views_of(folder, id) {
                        forget_from(state, &*view, id);
                    }
                }
                refresh_slot(state, folder, id);
                host::extensions_changed();
            }
        });
    }

    fn loading(&self, extension: ExtensionId, server: String, status: ide_extension_host::Status) {
        self.0.soon(move |state| {
            let key = (extension.as_str().to_owned(), server);
            state.packaged.loading.borrow_mut().insert(key, status);
            refresh_extension(state, extension.as_str());
        });
    }

    fn asked(&self, request: ide_extension_host::Request) {
        self.0.soon(move |state| {
            let extension = request.extension.clone();
            asking::asked(state, request);
            refresh_extension(state, extension.as_str());
        });
    }

    fn taught(&self, folder: PathBuf, server: Arc<PackagedServer>, extra: Option<Extra>) {
        self.0.soon(move |state| {
            for id in running::taught(state, &folder, &server, extra, &follower(state)) {
                refresh_slot(state, &folder, id);
            }
        });
    }

    fn stopped(&self, extension: ExtensionId) {
        self.0.soon(move |state| {
            for (folder, id) in running::stop_extension(state, extension.as_str()) {
                for view in views_of(&folder, id) {
                    forget_from(state, &*view, id);
                }
                refresh_slot(state, &folder, id);
            }
            host::extensions_changed();
        });
    }
}

/// The server of slot `id` ended and starts no more on its own: `view` loses all that came from it.
fn forget_from(state: &LspState, view: &dyn Editor, id: u64) {
    decorate::set_diagnostics_from(view, id, &[]);
    withdraw_from(state, view, id);
}

/// The server of slot `id` ended for now: `view` loses what it computed if that is its main server.
fn withdraw_from(state: &LspState, view: &dyn Editor, id: u64) {
    let is_main = view.lsp().borrow().slot == Some(id);
    if is_main {
        withdraw(state, view);
    }
}

/// The status bars of the editors whose servers are from `extension` follow it, and an open page that lists it.
fn refresh_extension(state: &LspState, extension: &str) {
    let workspaces = state.lsp_workspaces.workspaces.borrow().clone();
    for workspace in workspaces {
        let slots = workspace.slots.borrow().clone();
        for slot in slots.iter().filter(|slot| packaged::is_from(&slot.language, extension)) {
            for view in views_of(&workspace.root, slot.id) {
                status::refresh_in(state, &*view);
            }
        }
    }
    host::extensions_changed();
}

/// `event_arrived`, where a set of diagnostics waits while the user gives input and a newer set of the same document
/// replaces it before it shows, as the server's newest set is the whole truth for the document.
fn deliver(way: &Way, folder: PathBuf, id: u64, event: Event) {
    let Event::Diagnostics { uri, .. } = &event else {
        way.with(|state| event_arrived(state, &folder, id, event));
        return;
    };
    let key = ide_ui_common::defer::Key::Diagnostics {
        folder: folder.clone(),
        slot: id,
        uri: uri.as_str().to_string(),
    };
    let way = way.clone();
    host::defer(
        key,
        Box::new(move || {
            way.with(|state| event_arrived(state, &folder, id, event));
        }),
    );
}

/// What the server of slot `id` of the window of `folder` reported, taken in on the main thread.
fn event_arrived(state: &LspState, folder: &Path, id: u64, event: Event) {
    let Some(slot) = slot(state, folder, id) else { return };
    match event {
        Event::Diagnostics { .. } if !publishes(&slot) => {}
        Event::Diagnostics {
            uri,
            version,
            diagnostics,
        } => diagnostics_arrived(state, folder, id, (&uri, version), diagnostics.into()),
        #[cfg(feature = "selftest")]
        Event::Log { message, .. } if std::env::var_os("IDE_SELFTEST_SERVER_LOG").is_some() => {
            eprintln!("server log [{}]: {message}", slot.language.name());
        }
        Event::Notice { method, params } if method == TSSERVER_REQUEST => {
            bridge::forward(state, folder, &slot, &params);
        }
        Event::Notice { method, .. } => {
            let text = notice_text(&slot.language, &method);
            ide_ui_common::diag::report("language server notice", &method);
            *slot.message.borrow_mut() = Some(text);
            for view in views_of(folder, id) {
                status::refresh_in(state, &*view);
            }
        }
        Event::Status(Status::Starting) => {
            slot.progress.borrow_mut().clear();
            slot.settling.set(Settling::Busy);
        }
        Event::Status(Status::Running) => {
            if matches!(&*slot.state.borrow(), State::Running(server) if server.status() == Status::Running) {
                state.lsp_diagnostics.started(id, &slot.root);
            }
            for view in views_of(folder, id) {
                refresh_in(state, &*view);
            }
        }
        Event::Progress { token, progress } => {
            #[cfg(feature = "selftest")]
            slot.progress_at.set(Some(std::time::Instant::now()));
            progressed(&slot, token, progress);
        }
        Event::Message { level, message } => {
            if level == MessageType::ERROR || level == MessageType::WARNING {
                *slot.message.borrow_mut() = Some(message.clone());
            }
            ide_ui_common::diag::report("language server", message);
        }
        Event::Crashed { stderr, restarting, .. } => {
            crashed(state, &slot, &stderr, restarting);
            if !restarting {
                for view in views_of(folder, id) {
                    forget_from(state, &*view, id);
                }
            }
        }
        Event::Refresh(kind) => refreshed(state, folder, id, kind),
        Event::ApplyEdit { edit, reply, .. } => apply_asked(state, folder, &slot, &edit, reply),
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
    refresh_slot(state, folder, id);
}

/// Applies `edit`, which the server of `slot` in the window of `folder` sent on its own, and answers it with `reply`; the
/// first one while a command runs there only to the text the command was sent for.
fn apply_asked(
    state: &LspState,
    folder: &Path,
    slot: &Slot,
    edit: &WorkspaceEdit,
    reply: Reply<ApplyWorkspaceEditResponse>,
) {
    let asked = match &*slot.state.borrow() {
        State::Running(server) => state.commands.borrow_mut().take(|sent| sent.same(server)),
        _ => None,
    };
    edits::apply_kept(state, folder, edit, true, asked, move |applied, _| {
        reply.send(ApplyWorkspaceEditResponse {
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
    });
}

/// Whether the server of `slot` still runs, or starts again on its own after a crash; what an ended one sent before may
/// arrive later.
fn publishes(slot: &Slot) -> bool {
    matches!(&*slot.state.borrow(), State::Running(server)
        if !matches!(server.status(), Status::Failed | Status::Stopping | Status::Stopped))
}

/// The server of `slot` crashed: the work it reported is over, and without a restart what it published goes.
fn crashed(state: &LspState, slot: &Slot, stderr: &str, restarting: bool) {
    let why = last_words(stderr);
    if let Some(why) = &why {
        *slot.message.borrow_mut() = Some(why.clone());
    }
    let why = why.unwrap_or_default();
    ide_ui_common::diag::report("language server crashed", format!("restarting: {restarting}; {why}"));
    slot.progress.borrow_mut().clear();
    if !restarting {
        state.lsp_diagnostics.stopped(slot.id);
    }
}

/// The server of `slot` reported `progress` of the work `token`.
fn progressed(slot: &Slot, token: NumberOrString, progress: WorkDoneProgress) {
    let token = match token {
        NumberOrString::Number(n) => n.to_string(),
        NumberOrString::String(s) => s,
    };
    let mut all = slot.progress.borrow_mut();
    match progress {
        WorkDoneProgress::Begin(begin) => {
            if slot.settling.get() != Settling::Done {
                slot.settling.set(Settling::Busy);
            }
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

/// The server of slot `source` of the window of `folder` published `diagnostics` for the document and version
/// `about`: the own agent keeps them in `state`, and the editors of the file show them.
fn diagnostics_arrived(
    state: &LspState,
    folder: &Path,
    source: u64,
    about: (&Uri, Option<i32>),
    diagnostics: std::sync::Arc<[Diagnostic]>,
) {
    let _interval = ide_core::signpost::begin(ide_core::signpost::name!("diagnostics"));
    let (uri, version) = about;
    let Some(path) = uri::to_path(uri) else { return };
    state.lsp_diagnostics.publish_soon(&path, source, diagnostics.clone());
    for view in host::all_editors() {
        if view.document().path() == Some(&path) && view.project_root().as_deref() == Some(folder) {
            decorate::arriving::published(&*view, source, version, diagnostics.clone());
        }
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

/// What the status bar says for a server's own request `method`, such as ESLint missing in the project.
fn notice_text(language: &Language, method: &str) -> String {
    match method {
        "eslint/noLibrary" => splat_i18n::t("ESLint im Projekt nicht installiert").to_string(),
        "eslint/noConfig" => splat_i18n::t("ESLint findet keine Konfiguration").to_string(),
        "eslint/probeFailed" => splat_i18n::t("ESLint konnte das Projekt nicht prüfen").to_string(),
        _ => tf("{}: {}", &[language.name(), method]),
    }
}

/// The last line a server wrote before it crashed, without the calls that led there, which are indented below it.
fn last_words(stderr: &str) -> Option<String> {
    let lines = stderr.lines().rev();
    let mut said = lines.filter(|line| !line.trim().is_empty() && !line.starts_with(char::is_whitespace));
    said.next().map(|line| line.trim_end().to_owned())
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::path::Path;

    use ide_lsp::lsp_types::{Diagnostic, NumberOrString, WorkDoneProgress, WorkDoneProgressBegin};
    use ide_lsp::{Cancel, Language};

    use super::{crashed, last_words, progress_text, progressed};
    use crate::LspState;
    use crate::held::servers::{Slot, State};

    #[test]
    fn a_crash_ends_the_work_reported_and_the_last_one_takes_the_diagnostics_along() {
        let state = LspState::default();
        let slot = Slot {
            id: 7,
            language: Language::Go,
            root: "/nowhere".into(),
            state: RefCell::new(State::Finding(Cancel::new())),
            progress: RefCell::default(),
            settling: Cell::default(),
            #[cfg(feature = "selftest")]
            progress_at: Cell::new(None),
            message: RefCell::default(),
            hold: Cell::default(),
            timer: Cell::new(false),
        };
        let file = Path::new("/nowhere/a.go");
        state.lsp_diagnostics.started(slot.id, &slot.root);
        let found = vec![Diagnostic::default()];
        state.lsp_diagnostics.publish_as(1, file, slot.id, found.into());
        for restarting in [true, false] {
            let begin = WorkDoneProgress::Begin(WorkDoneProgressBegin {
                title: "Loading packages".into(),
                ..WorkDoneProgressBegin::default()
            });
            progressed(&slot, NumberOrString::Number(1), begin);
            assert_eq!(slot.progress.borrow().len(), 1);
            crashed(&state, &slot, "panic: gone\n", restarting);
            assert!(slot.progress.borrow().is_empty());
            assert_eq!(state.lsp_diagnostics.sent(file).len(), usize::from(restarting));
        }
    }

    #[test]
    fn a_crash_is_told_by_its_error_and_not_by_the_calls_that_led_there() {
        let said = "starting\nException in thread \"main\": 27.0.1.1\n\tat a.B.c(B.java:1)\n\n\tat a.D.e(D.java:2)\n";
        assert_eq!(
            last_words(said).as_deref(),
            Some("Exception in thread \"main\": 27.0.1.1")
        );
        assert_eq!(last_words("\n  \n"), None);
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
