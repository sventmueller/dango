//! Keeps close requests on disk before the Mac removes the tabs (E438, C11).

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;
use std::time::Duration;

use ide_core::main_thread::main_after;
use ide_server_sessions::tabs::closes::{self, change};
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::{TabId, WindowId};
use ide_wire::TabList;
use splat_i18n::{t, tf};

use super::plan::Closing;
use super::{ASK, Local, local_of};
use crate::context::AppContext;
use crate::window::WindowController;

/// Lets a close proceed now if nothing needs to be recorded. Otherwise, waits off the main thread and calls `then`
/// once the requests are on disk. A failure leaves the documents open.
pub(crate) fn keep_before<'a>(
    controller: &WindowController,
    documents: impl IntoIterator<Item = (&'a WindowController, TabId)>,
    then: impl FnOnce(&WindowController) + 'static,
) -> bool {
    let cx = controller.context();
    if crate::session::is_quitting(cx) {
        return true;
    }
    let documents: Vec<_> = documents.into_iter().collect();
    let to_close: Vec<_> = documents
        .iter()
        .filter_map(|&(window, tab)| {
            let local = local_of(window, tab)?;
            let request = closing_of(cx, &local)?;
            Some((window.id(), tab, local, request))
        })
        .collect();
    if to_close.is_empty() {
        return true;
    }
    let windows: HashSet<_> = documents.iter().map(|(window, _)| window.id()).collect();
    let revisions = edits(cx, &windows);
    let requests: HashSet<_> = to_close.iter().map(|(_, _, _, request)| request.clone()).collect();
    let (back, window) = (cx.back(), controller.id());
    let recorded = requests.clone();
    let queued = change(requests, HashSet::new(), move |result| {
        back.with(|cx| match result {
            Ok(()) => {
                for request in &recorded {
                    cx.server_tabs().bindings.close(request);
                }
                for request in recorded {
                    send(cx, request);
                }
                let changed = edited_since(cx, &windows, &revisions);
                if changed > 0 {
                    // Finish the recorded server closes themselves and keep any newly edited documents open.
                    keep_copies(cx, &windows);
                    for (id, tab, local, _) in to_close {
                        if let Some(window) = cx.windows().get(id.get())
                            && local_of(&window, tab).as_ref() == Some(&local)
                        {
                            window.tabs().close_now(tab);
                        }
                    }
                    if let Some(window) = cx.windows().get(window.get()) {
                        window.show_notice(&tf(
                            "{} Dateien haben ungesicherte Änderungen.",
                            &[&changed.to_string()],
                        ));
                    }
                } else if let Some(window) = cx.windows().get(window.get()).filter(|window| !window.is_closed()) {
                    then(&window);
                }
            }
            Err(error) => {
                keep_copies(cx, &windows);
                failed(cx, window, &error);
            }
        });
    });
    if let Err(error) = queued {
        // The editor close checks may already have let unsaved copies go.
        keep_copies(cx, &documents.iter().map(|(window, _)| window.id()).collect());
        failed(cx, window, &error);
    }
    false
}

type Revisions = HashMap<EditorSerial, ide_document::Revision>;

fn edits(cx: &AppContext, windows: &HashSet<WindowId>) -> Revisions {
    let mut revisions = Revisions::new();
    for window in windows.iter().filter_map(|id| cx.windows().get(id.get())) {
        for view in window
            .tabs()
            .ids()
            .into_iter()
            .filter_map(|tab| crate::editor::editor_of_tab(&*window, tab))
        {
            let document = view.document();
            if document.is_dirty() {
                revisions.insert(view.serial(), document.revision());
            }
        }
    }
    revisions
}

fn edited_since(cx: &AppContext, windows: &HashSet<WindowId>, before: &Revisions) -> usize {
    edits(cx, windows)
        .iter()
        .filter(|(serial, revision)| before.get(serial) != Some(*revision))
        .count()
}

fn keep_copies(cx: &AppContext, windows: &HashSet<WindowId>) {
    for window in windows.iter().filter_map(|id| cx.windows().get(id.get())) {
        crate::editor::store_copies(&*window);
    }
}

fn failed(cx: &AppContext, window: WindowId, error: &io::Error) {
    ide_core::diag::report("keeping the tabs to close", error);
    if let Some(window) = cx.windows().get(window.get()) {
        window.show_notice(&tf("{} ist fehlgeschlagen: {}", &[t("Schließen"), &error.to_string()]));
    }
}

/// Records a close from a document teardown, or one whose server id only arrived after the document was gone.
pub(crate) fn closing(controller: &WindowController, tab: TabId) {
    let cx = controller.context();
    if !crate::session::is_quitting(cx)
        && let Some(local) = local_of(controller, tab)
    {
        close_kept(cx, &local);
    }
}

pub(super) fn close_kept(cx: &AppContext, local: &Local) {
    let Some(request) = closing_of(cx, local) else { return };
    cx.server_tabs().bindings.close(&request);
    save_late(cx, request.clone());
    send(cx, request);
}

fn closing_of(cx: &AppContext, local: &Local) -> Option<Closing> {
    cx.server_tabs().bindings.closing_of(local)
}

/// A late close has no document to keep open. Keep trying to record it while the server still owes a confirmation.
fn save_late(cx: &AppContext, request: Closing) {
    if !cx.server_tabs().bindings.kept().closing.contains(&request) {
        return;
    }
    let back = cx.back();
    let retry = request.clone();
    let queued = change(HashSet::from([request.clone()]), HashSet::new(), move |result| {
        if let Err(error) = result {
            back.with(|cx| retry_late(cx, retry, &error));
        }
    });
    if let Err(error) = queued {
        retry_late(cx, request, &error);
    }
}

fn retry_late(cx: &AppContext, request: Closing, error: &io::Error) {
    ide_core::diag::report("keeping a late tab close", error);
    let back = cx.back();
    main_after(Duration::from_secs(2), move || {
        back.with(|cx| save_late(cx, request));
    });
}

/// Sends a close until its server confirms it or lists the workspace without the tab.
fn send(cx: &AppContext, request: Closing) {
    let client = match &request.server {
        Some(bin) => crate::server_agents::host_client(cx, bin),
        None => cx.server().client(),
    };
    let tabs = cx.server_tabs();
    let Some(client) = client else { return };
    if !tabs.closes_sending.borrow_mut().insert(request.clone()) {
        return;
    }
    let back = cx.back();
    let asked = request.clone();
    let then = crate::server_agents::on_main(move |result: bool| {
        back.with(|cx| {
            let tabs = cx.server_tabs();
            tabs.closes_sending.borrow_mut().remove(&asked);
            if result && tabs.bindings.kept_mut().closing.remove(&asked) {
                // Discard any list asked for before the server took the close.
                tabs.bindings.changed();
                forget(vec![asked]);
            }
        });
    });
    ide_core::thread::detach_answering(
        "server-close-tab",
        then,
        move |then| match client.close_tab(&request.id, ASK) {
            Ok(()) => then(true),
            Err(error) => {
                ide_core::diag::report("closing a tab on the server", &error);
                then(matches!(error, ide_server::AskError::Refused(why) if why.is(ide_wire::refusal::GONE)));
            }
        },
        |then, error| {
            ide_core::diag::report("closing a tab on the server", error);
            then(false);
        },
    );
}

pub(super) fn took_in(cx: &AppContext, server: Option<&Path>, lists: &[TabList]) {
    let tabs = cx.server_tabs();
    let removed = tabs.bindings.kept_mut().forget_closed(server, lists);
    forget(removed);
    let due = tabs.bindings.kept().due_closes(server, lists);
    for request in due {
        send(cx, request);
    }
}

pub(super) fn forget(removed: Vec<Closing>) {
    if !removed.is_empty()
        && let Err(error) = change(HashSet::new(), removed.into_iter().collect(), |result| {
            if let Err(error) = result {
                ide_core::diag::report("removing confirmed tab closes", error);
            }
        })
    {
        ide_core::diag::report("removing confirmed tab closes", error);
    }
}

/// Both local and remote lists wait until the existing close requests have been loaded.
pub(super) fn loaded(cx: &AppContext) -> bool {
    let tabs = cx.server_tabs();
    if tabs.closes_loaded.get() {
        return true;
    }
    if tabs.closes_reading.replace(true) {
        return false;
    }
    let back = cx.back();
    let asked = closes::load(move |result| {
        back.with(|cx| match result {
            Some(Ok(requests)) => {
                cx.server_tabs().bindings.kept_mut().closing.extend(requests);
                load_finished(cx);
            }
            Some(Err(error)) if error.kind() == io::ErrorKind::InvalidData => {
                // The old file stays in place. New closes report the error until the journal can be read again.
                ide_core::diag::report("reading tab closes", error);
                load_finished(cx);
            }
            Some(Err(error)) => {
                ide_core::diag::report("reading tab closes", error);
                retry_load(cx, Duration::from_secs(2));
            }
            None => retry_load(cx, Duration::from_secs(2)),
        });
    });
    if !asked {
        retry_load(cx, Duration::from_millis(100));
    }
    false
}

fn load_finished(cx: &AppContext) {
    cx.server_tabs().closes_reading.set(false);
    cx.server_tabs().closes_loaded.set(true);
    super::follow_all(cx);
}

fn retry_load(cx: &AppContext, delay: Duration) {
    let back = cx.back();
    main_after(delay, move || {
        back.with(|cx| {
            cx.server_tabs().closes_reading.set(false);
            loaded(cx);
        });
    });
}
