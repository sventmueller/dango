//! The app as the agent sessions that run in servers reach it (E291): the app context as the `Host` of
//! `ide_server_sessions`, with its AI tabs and its lists of the servers' tabs.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use ide_core::explain::Explained;
use ide_secrets::SecretStore;
use ide_server::Client;
use ide_server_sessions::tabs::{Local, TabStart};
use ide_server_sessions::{AgentTabs, Agents, Greeting, Host, ListedTabs, Return, Settled, Way};
use ide_session::SessionId;
use ide_ui_agent::{Rested, Sleeper};
use ide_wire::TabEntry;

use crate::window::AppContext;

/// The sessions the AI tabs start, in the server where they can be.
pub(crate) fn tab_sessions(cx: &AppContext) -> Rc<dyn ide_ui_agent::Sessions> {
    ide_server_sessions::tab_sessions(cx, crate::leitstand::tab_sessions(cx.back()))
}

impl Return for crate::window::Back {
    fn with(&self, f: &mut dyn FnMut(&dyn Host)) {
        let _ = crate::window::Back::with(self, |cx| f(&**cx));
    }
}

impl From<crate::window::Back> for ide_server_sessions::Back {
    fn from(back: crate::window::Back) -> ide_server_sessions::Back {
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
        self.session().is_quitting()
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

    fn server_needed(&self) {
        crate::server_link::needed(self);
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

    fn asked_there(&self, bin: &Path, client: &Arc<Client>, question: ide_server::Question) {
        crate::mcp::errands::asked_there(self, bin, client, question);
    }

    fn told_there(&self, addon: &str, event: &ide_wire::Content) {
        crate::mcp::errands::told(self, addon, event);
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

    fn follows_there(&self, bin: &Path) -> bool {
        crate::server_tabs::follows_there(self, bin)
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
