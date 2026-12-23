//! The app as the agent sessions that run in servers reach it (E291, docs/phase-22.md): the sessions themselves, with
//! what the app keeps of them, their calls and how they are joined again, are `ide_server_sessions`' (E510); here is
//! what only the app knows, its context, its tabs and windows, its connection to its server and the Mac's wake.

use std::cell::RefCell;
use std::path::Path;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::Arc;

use block2::RcBlock;
use ide_companion::wire::WindowEvent;
use ide_core::explain::Explained;
use ide_secrets::SecretStore;
use ide_server::Client;
use ide_server_sessions::tabs::{Local, TabStart};
use ide_server_sessions::{AgentTabs, Greeting, Host, ListedTabs, Return, Settled};
use ide_session::SessionId;
use ide_ui_agent::{Rested, Sleeper};
use ide_wire::TabEntry;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSWorkspace, NSWorkspaceDidWakeNotification};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSOperationQueue};

use crate::context::AppContext;

pub(crate) use ide_server_sessions::{
    Agents, Answered, Backoff, Joined, Opening, Reconnects, Served, TerminalAsk, Way, came_to_front, connected,
    disconnected, factory_connected, factory_disconnected, factory_fed, fed, follows, host_client, host_clients,
    joining, joining_own, listed, off_main, on_main, open, sessions_changed, sleeps, terminal_apart, terminal_tab,
    unreachable,
};

/// The sessions the AI tabs start, in the server where they can be.
pub(crate) fn tab_sessions(cx: &AppContext) -> Rc<dyn ide_ui_agent::Sessions> {
    ide_server_sessions::tab_sessions(cx, crate::leitstand::tab_sessions(cx.back()))
}

/// Answers the server's `question` with what this app's editor knows (E291), sending it off the main thread.
pub(crate) fn asked(cx: &AppContext, question: ide_server::Question) {
    let Some(client) = cx.server().client() else {
        return;
    };
    let answer = match question.call.read() {
        Ok(WindowEvent::Diagnostics { root, path }) => {
            ide_wire::Content::of(&ide_ui_lsp::agent_diagnostics(&root).diagnostics(path.as_deref())).ok()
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

/// The observer of the Mac's wake, after which every connection is asked at once.
#[derive(Default)]
pub(crate) struct Wake(RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>>);

impl Drop for Wake {
    fn drop(&mut self) {
        if let Some(observer) = self.0.borrow_mut().take() {
            let center = NSWorkspace::sharedWorkspace().notificationCenter();
            // SAFETY: The token came from this center's block-based `addObserverForName` and is removed only here.
            unsafe { center.removeObserver(observer.as_ref()) };
        }
    }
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

impl Return for crate::leitstand::Back {
    fn with(&self, f: &mut dyn FnMut(&dyn Host)) {
        let _ = crate::leitstand::Back::with(self, |cx| f(&**cx));
    }
}

impl From<crate::leitstand::Back> for ide_server_sessions::Back {
    fn from(back: crate::leitstand::Back) -> ide_server_sessions::Back {
        ide_server_sessions::Back::new(back)
    }
}

impl Host for AppContext {
    fn server_agents(&self) -> &Rc<Agents> {
        AppContext::server_agents(self)
    }

    fn back(&self) -> ide_server_sessions::Back {
        AppContext::back(self).into()
    }

    fn client(&self) -> Option<Arc<Client>> {
        self.server().client()
    }

    fn outdated(&self) -> Option<Explained> {
        self.server().outdated()
    }

    fn is_quitting(&self) -> bool {
        crate::session::is_quitting(self)
    }

    fn when_settled(&self, then: Settled) {
        crate::server_link::when_settled(self, move |cx| then(cx));
    }

    fn look_for_server(&self) {
        crate::server_link::retry(self);
    }

    fn look_for_server_after_pause(&self) {
        crate::server_link::retry_after_pause(self);
    }

    fn connections(&self) -> Arc<dyn SecretStore> {
        self.secrets().connections()
    }

    fn server_installed(&self, folder: &Path) -> bool {
        ide_ui_remote::remote_of(folder).is_some_and(|remote| remote.has_server())
    }

    fn factory_way(&self, session: SessionId) -> Option<(Arc<dyn Way>, u64)> {
        crate::leitstand::remote::factory_way(self, session)
    }

    fn greeting(&self) -> Greeting {
        crate::ci_rules::tell
    }
}

impl AgentTabs for AppContext {
    fn session_fed(&self, session: SessionId) {
        ide_ui_agent::session_fed(self.agent(), session);
    }

    fn session_link_changed(&self, session: SessionId) {
        ide_ui_agent::session_link_changed(self.agent(), session);
    }

    fn session_changed(&self, session: SessionId) {
        ide_ui_agent::session_changed(self.agent(), session);
    }

    fn session_resynced(&self, session: SessionId) {
        ide_ui_agent::session_resynced(self.agent(), session);
    }

    fn session_shown(&self, session: SessionId) -> bool {
        ide_ui_agent::session_shown(self.agent(), session)
    }

    fn session_needed(&self, session: SessionId) -> bool {
        ide_ui_agent::session_needed(self.agent(), session)
    }

    fn session_rests(&self, session: SessionId, sleeper: &Sleeper) {
        ide_ui_agent::session_rests(self.agent(), session, sleeper);
    }

    fn session_rested(&self, sleeper: &Sleeper, now: &Rested) {
        ide_ui_agent::session_rested(self.agent(), sleeper, now);
    }

    fn retry_unclear(&self) {
        ide_ui_agent::retry_unclear(self.agent());
    }
}

impl ListedTabs for AppContext {
    fn follow_there(&self, bin: &Path) {
        crate::server_tabs::follow_there(self, bin);
    }

    fn begin(&self) {
        crate::server_tabs::begin(self);
    }

    fn began(&self, thread: Option<String>, entry: Option<&TabEntry>) {
        crate::server_tabs::began(self, thread, entry);
    }

    fn began_there(&self, bin: &Path, thread: Option<String>, entry: Option<&TabEntry>) {
        crate::server_tabs::began_there(self, bin, thread, entry);
    }

    fn tab_start(&self, thread: Option<&str>, agent: &str, folder: &Path) -> Option<TabStart> {
        crate::server_tabs::tab_start(self, thread, agent, folder)
    }

    fn tab_start_there(&self, client: &Client, bin: &Path, thread: Option<&str>, agent: &str) -> Option<TabStart> {
        crate::server_tabs::tab_start_there(self, client, bin, thread, agent)
    }

    fn open_key(&self, local: &Local) -> String {
        self.server_tabs().bindings().open_key(local)
    }

    fn open_refused(&self, local: &Local) {
        self.server_tabs().bindings().open_refused(local);
    }
}
