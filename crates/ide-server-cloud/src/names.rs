//! The ids the iPhone knows the server's threads by (E404): a thread keeps the id the server first named it by, also
//! once the tab behind it gains a session of the server or loses it, since the iPhone's screen of a thread stays bound
//! to one id. The earlier id is resolved to what runs now wherever the iPhone hands one in. A tab the server keeps
//! goes by its own id from the start, which outlives a restart of the server (F7).

use ide_companion::Backing;
use ide_server_agents::sessions::Agent;
use ide_server_tabs::{Tab, Workspace};

use super::Host;
use super::ids::Ids;

fn key(ids: &Ids, kind: &str, value: &str) -> String {
    format!("{}|{kind}|{value}", ids.prefix)
}

/// The keys of the thread `tab` shows: its thread, its agent's conversation and the client's tab.
pub(crate) fn tab_keys(ids: &Ids, tab: &Tab) -> Vec<String> {
    let client = tab.client.as_ref();
    let mut keys = Vec::new();
    if let Some(thread) = client.and_then(|client| client.thread.as_deref()) {
        keys.push(key(ids, "thread", thread));
    }
    if let Backing::Agent(conversation) = &tab.backing
        && !conversation.is_empty()
    {
        keys.push(key(ids, "conversation", conversation));
    }
    if let Some(client) = client {
        keys.push(key(ids, "client", &client.client));
    }
    if tab.kept() {
        keys.push(key(ids, "tab", &tab.id));
    }
    keys
}

/// The keys of the thread of session `agent`: its thread and its agent's conversation.
pub(crate) fn agent_keys(ids: &Ids, agent: &Agent) -> Vec<String> {
    let mut keys = vec![key(ids, "thread", &agent.thread.id().to_string())];
    if let Some(conversation) = agent.thread.session() {
        keys.push(key(ids, "conversation", conversation));
    }
    keys
}

/// The id the iPhone knows session `agent` by, `tab` the tab that shows it if one does. A session of a tab the server
/// keeps goes by the tab's id, which stays over its starts and the server's restarts.
pub(crate) fn of_agent(hub: &dyn Host, ids: &Ids, agent: &Agent, tab: Option<&Tab>) -> String {
    let own = match tab {
        Some(tab) => tab.kept().then(|| tab.clone()),
        None => kept_tab_of(hub, agent),
    };
    let mut keys = agent_keys(ids, agent);
    keys.extend(tab.or(own.as_ref()).map(|tab| tab_keys(ids, tab)).unwrap_or_default());
    let sticky = hub.companion().names().sticky(&keys, ids.agent(agent.id));
    own.map_or(sticky, |tab| ids.tab(&tab.id))
}

/// The tab of the server's own that `agent` runs behind.
fn kept_tab_of(hub: &dyn Host, agent: &Agent) -> Option<Tab> {
    let kept = hub.tabs().kept();
    let mut tabs = kept.workspaces.into_iter().flat_map(|workspace| workspace.tabs);
    tabs.find(|tab| tab.kept() && super::behind::runs(std::slice::from_ref(agent), tab))
}

/// The id the iPhone knows `tab` by, which only its client has.
pub(crate) fn of_client_tab(hub: &dyn Host, ids: &Ids, tab: &Tab, client: &str) -> String {
    hub.companion().names().sticky(&tab_keys(ids, tab), ids.client(client))
}

/// The id the iPhone knows the server's tab `tab` by while nothing of it runs.
pub(crate) fn of_kept_tab(hub: &dyn Host, ids: &Ids, tab: &Tab) -> String {
    hub.companion().names().sticky(&tab_keys(ids, tab), ids.tab(&tab.id));
    ids.tab(&tab.id)
}

/// What `target`, an id the iPhone knows, names now: the server's session of the thread it was first shown as, else
/// the client's tab of it; `target` itself for an id the server did not name a thread by.
pub(crate) fn resolve(hub: &dyn Host, ids: &Ids, agents: &[Agent], target: &str) -> String {
    if let Some(id) = ids.tab_of(target) {
        return of_tab_now(hub, ids, agents, id).unwrap_or_else(|| target.to_owned());
    }
    let keys = hub.companion().names().keys_of(target);
    if keys.is_empty() {
        return target.to_owned();
    }
    let known = |found: Vec<String>| found.iter().any(|key| keys.contains(key));
    if let Some(agent) = agents.iter().find(|agent| known(agent_keys(ids, agent))) {
        return ids.agent(agent.id);
    }
    let kept = hub.tabs().kept();
    let shown = (kept.workspaces.iter())
        .filter(|workspace| workspace.live.is_some())
        .flat_map(|workspace| workspace.tabs.iter());
    for tab in shown.filter(|tab| known(tab_keys(ids, tab))) {
        if let Some(agent) = super::behind::backing(agents, tab) {
            return ids.agent(agent.id);
        }
        if let Some(client) = &tab.client {
            return ids.client(&client.client);
        }
    }
    let mut own = (kept.workspaces.iter().flat_map(|workspace| workspace.tabs.iter())).filter(|tab| tab.kept());
    if let Some(tab) = own.find(|tab| known(tab_keys(ids, tab))) {
        if let Some(agent) = super::behind::backing(agents, tab) {
            return ids.agent(agent.id);
        }
        return tab
            .terminal()
            .map_or_else(|| ids.tab(&tab.id), |terminal| ids.terminal(terminal));
    }
    target.to_owned()
}

/// What runs now behind the server's tab `id`: its session or its terminal.
fn of_tab_now(hub: &dyn Host, ids: &Ids, agents: &[Agent], id: &str) -> Option<String> {
    let (_, tab) = hub.tabs().tab(id)?;
    if let Some(agent) = super::behind::backing(agents, &tab) {
        return Some(ids.agent(agent.id));
    }
    tab.terminal().map(|terminal| ids.terminal(terminal))
}

/// The kept workspace the iPhone knows as `id`.
pub(crate) fn workspace_of(hub: &dyn Host, ids: &Ids, id: &str) -> Option<Workspace> {
    (hub.tabs().kept().workspaces.into_iter()).find(|workspace| ids.workspace(&workspace.folder) == id)
}
