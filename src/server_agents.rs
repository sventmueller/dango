//! The app as the agent sessions that run in servers reach it (E291, docs/phase-22.md): the sessions themselves, with
//! what the app keeps of them, their calls and how they are joined again, are `ide_server_sessions`' (E510); here is
//! what only the app knows, its context, its tabs and windows, its connection to its server and the Mac's wake.

use std::path::Path;
use std::ptr::NonNull;
use std::sync::Arc;

use block2::RcBlock;
use ide_companion::wire::WindowEvent;
use ide_core::explain::Explained;
use ide_secrets::SecretStore;
use ide_server::Client;
use objc2_app_kit::{NSWorkspace, NSWorkspaceDidWakeNotification};
use objc2_foundation::{NSNotification, NSOperationQueue};

use crate::window::AppContext;

pub(crate) use ide_server_sessions::{
    Answered, Joined, Opening, Served, TerminalAsk, Way, came_to_front, connected, disconnected, factory_connected,
    factory_disconnected, factory_fed, fed, follows, host_client, host_clients, joining, joining_own, listed, off_main,
    on_main, open, sessions_changed, sleeps, terminal_apart, terminal_tab, unreachable,
};

/// Answers the server's `question` with what this app's editor knows, sending it off the main thread.
pub(crate) fn asked(cx: &AppContext, question: ide_server::Question) {
    let Some(client) = cx.server().client() else {
        return;
    };
    let asked = question.call.read();
    if let Ok(WindowEvent::Unsaved { path }) = asked {
        let open = crate::editor::unsaved_below(cx.editor(), Path::new("/"));
        off_main(move || {
            let is_unsaved = ide_ui_agent::own_agent::holds(&open, &path);
            let answer = ide_wire::Content::of(&is_unsaved)
                .inspect_err(|error| ide_core::diag::report("telling the server of unsaved files", error));
            client.answer(&question, answer.ok());
        });
        return;
    }
    let answer = match asked {
        Ok(WindowEvent::Diagnostics { root, path }) => {
            ide_wire::Content::of(&ide_ui_lsp::agent_diagnostics(cx.lsp(), &root).diagnostics(path.as_deref())).ok()
        }
        _ => None,
    };
    off_main(move || {
        client.answer(&question, answer);
    });
}

/// Has the heartbeat ask `client`'s server from now on; `silent` hears on the main thread that it stopped answering.
pub(crate) fn follow_health(
    cx: &AppContext,
    client: &Arc<Client>,
    silent: impl FnOnce(&AppContext, Arc<Client>) + 'static,
) {
    let back = cx.back();
    ide_server_sessions::follow_health(cx, client, move |_, client| {
        back.with(|cx| silent(cx, client));
    });
}

/// Runs `then` with the connection to the server of the machine whose stand-ins are in `bin`, made where none is open,
/// or why there is none where the server is of another version.
pub(crate) fn with_host(
    cx: &AppContext,
    bin: &Path,
    then: impl FnOnce(&AppContext, Result<Arc<Client>, Option<Explained>>) + 'static,
) {
    let back = cx.back();
    ide_server_sessions::with_host(cx, bin, move |_, client| {
        back.with(|cx| then(cx, client));
    });
}

/// A connection of its own to the server of the machine whose stand-ins are in `bin`, which knows the CI host rules;
/// blocks for as long as ssh takes, so never on the main thread.
pub(crate) fn connect_host(bin: &Path, store: Option<&Arc<dyn SecretStore>>) -> Result<Client, Option<Explained>> {
    ide_server_sessions::connect_host(bin, store, crate::ci_rules::tell)
}

/// [`connect_host`], with the SHA-256 in hexadecimal of the certificate the server proved, where the way was direct.
pub(crate) fn connect_host_pinned(
    bin: &Path,
    store: Option<&Arc<dyn SecretStore>>,
) -> Result<(Client, Option<String>), Option<Explained>> {
    ide_server_sessions::connect_host_pinned(bin, store, crate::ci_rules::tell)
}

/// Starts the heartbeat and the check after each wake, once, as the app launches.
pub(crate) fn watch_health(cx: &AppContext) {
    let wake = cx.server_wake();
    if wake.0.borrow().is_some() {
        return;
    }
    let back = cx.back();
    let block = RcBlock::new(move |_: NonNull<NSNotification>| {
        ide_core::main_thread::guarded((), || {
            back.with(|cx| ide_server_sessions::check_health(&**cx));
        });
    });
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: The name is the framework's own constant, which lives as long as the process.
    let name = unsafe { NSWorkspaceDidWakeNotification };
    // SAFETY: The main queue runs the block on the main thread, where what it captures lives, and the token is removed
    // when the watch drops.
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(name),
            None,
            Some(&NSOperationQueue::mainQueue()),
            &block,
        )
    };
    *wake.0.borrow_mut() = Some(token);
    ide_server_sessions::watch_health(cx);
}
