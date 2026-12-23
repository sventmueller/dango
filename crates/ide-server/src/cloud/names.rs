//! The ids the iPhone knows the server's threads by (E404): a thread keeps the id the server first named it by, also
//! once the tab behind it gains a session of the server or loses it, since the iPhone's screen of a thread stays bound
//! to one id. The earlier id is resolved to what runs now wherever the iPhone hands one in. A tab the server keeps
//! goes by its own id from the start, which outlives a restart of the server (F7).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ide_companion::Backing;
use ide_core::LockRepairing;

use super::Host;
use super::ids::Ids;
use crate::sessions::Agent;
use crate::tabs::Tab;

/// How long a name outlives the last snapshot or thread record that used it.
const KEPT: Duration = Duration::from_secs(60 * 60);

/// The id each thread was first shown by, under every key it is known by.
#[derive(Default)]
pub(crate) struct Names {
    named: Mutex<HashMap<String, (String, Instant)>>,
}

impl Names {
    /// Every change under the lock is a single map operation, so a panic leaves no half-done entry to repair.
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, (String, Instant)>> {
        self.named.lock_repairing("the ids of the companion's threads", |_| {})
    }

    /// The id the thread known by `keys` was first shown by; `natural` for one not shown before, which keeps it from
    /// now on. The first key that has a name wins.
    pub(crate) fn sticky(&self, keys: &[String], natural: String) -> String {
        let now = Instant::now();
        let mut named = self.lock();
        named.retain(|_, (_, seen)| now.duration_since(*seen) < KEPT);
        let id = (keys.iter())
            .find_map(|key| named.get(key))
            .map_or(natural, |(id, _)| id.clone());
        for key in keys {
            named.insert(key.clone(), (id.clone(), now));
        }
        id
    }

    /// The keys of the thread first shown as `id`.
    fn keys_of(&self, id: &str) -> Vec<String> {
        let named = self.lock();
        (named.iter())
            .filter(|(_, (named, _))| named == id)
            .map(|(key, _)| key.clone())
            .collect()
    }
}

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
/// keeps goes by the tab's id, which stays over its starts and the server's restarts (F7).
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
    tabs.find(|tab| tab.kept() && super::snapshot::runs(std::slice::from_ref(agent), tab))
}

/// The id the iPhone knows `tab` by, which only its client has.
pub(crate) fn of_client_tab(hub: &dyn Host, ids: &Ids, tab: &Tab, client: &str) -> String {
    hub.companion().names().sticky(&tab_keys(ids, tab), ids.client(client))
}

/// The id the iPhone knows the server's tab `tab` by while nothing of it runs (docs/phase-30.md, E442).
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
        if let Some(agent) = super::snapshot::backing(agents, tab) {
            return ids.agent(agent.id);
        }
        if let Some(client) = &tab.client {
            return ids.client(&client.client);
        }
    }
    let mut own = (kept.workspaces.iter().flat_map(|workspace| workspace.tabs.iter())).filter(|tab| tab.kept());
    if let Some(tab) = own.find(|tab| known(tab_keys(ids, tab))) {
        if let Some(agent) = super::snapshot::backing(agents, tab) {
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
    if let Some(agent) = super::snapshot::backing(agents, &tab) {
        return Some(ids.agent(agent.id));
    }
    tab.terminal().map(|terminal| ids.terminal(terminal))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_keeps_the_id_it_was_first_shown_by_under_each_of_its_keys() {
        let names = Names::default();
        let (tab, thread) = ("p|client|c-1".to_owned(), "p|thread|t-1".to_owned());
        assert_eq!(names.sticky(std::slice::from_ref(&tab), "p-c1".into()), "p-c1");
        let both = [thread.clone(), tab.clone()];
        assert_eq!(names.sticky(&both, "p-a7".into()), "p-c1", "the session runs now");
        assert_eq!(names.sticky(std::slice::from_ref(&thread), "p-a7".into()), "p-c1");
        let mut keys = names.keys_of("p-c1");
        keys.sort();
        assert_eq!(keys, [tab, thread]);
        assert!(names.keys_of("p-a7").is_empty());
        assert_eq!(names.sticky(&["p|thread|t-2".into()], "p-a8".into()), "p-a8");
    }
}
