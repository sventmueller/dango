//! The server as the iPhone sees it (stage 5): the workspaces and tabs Mac clients reported, which the server keeps when
//! the app is gone, with the state of its own terminals and agent sessions laid over them; what it runs that no tab
//! names joins the workspace of its folder. The same snapshot goes to iCloud and over the direct way.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use ide_companion::{Backing, Device, Kind, Session, Snapshot, Status, Workspace as Shown};
use ide_wire::TerminalInfo;

use super::state::{Agent, Ids, folder_name, shown};
use super::{names, view};
use crate::bridge::Identity;
use crate::hub::Hub;
use crate::tabs::{Tab, Workspace};

/// What the snapshot reads: the server's terminals and sessions.
struct Running<'a> {
    terminals: HashMap<u64, TerminalInfo>,
    agents: &'a [Agent],
    used_terminals: HashSet<u64>,
    used_agents: HashSet<u64>,
}

impl Running<'_> {
    /// The server's session behind `tab`.
    fn agent(&self, tab: &Tab) -> Option<&Agent> {
        self.agents.iter().find(|agent| backs(agent, tab))
    }
}

/// Whether `agent` runs behind `tab`: by the number the server keeps, the agent's id for it, or, before the agent
/// named it, the thread the client's tab shares with it.
fn backs(agent: &Agent, tab: &Tab) -> bool {
    if tab.kind != Kind::Agent {
        return false;
    }
    let named = match &tab.backing {
        Backing::Agent(conversation) => !conversation.is_empty() && agent.thread.session() == Some(conversation),
        Backing::Terminal(_) => return false,
        Backing::Client => false,
    };
    let thread = (tab.client.as_ref()).and_then(|client| client.thread.as_deref());
    tab.session == Some(agent.id) || named || thread == Some(agent.thread.id().to_string().as_str())
}

/// Whether a session of `agents` runs behind `tab`.
pub(crate) fn runs(agents: &[Agent], tab: &Tab) -> bool {
    backing(agents, tab).is_some()
}

/// The session of `agents` that runs behind `tab`.
pub(crate) fn backing<'a>(agents: &'a [Agent], tab: &Tab) -> Option<&'a Agent> {
    agents.iter().find(|agent| backs(agent, tab))
}

/// The permission modes the client that shows `agent` reports for its tab, which alone knows Plan+ (E397).
pub(crate) fn client_modes(hub: &Hub, agent: &Agent) -> Option<Vec<ide_companion::ModeChoice>> {
    let kept = hub.tabs().kept();
    let shown = (kept.workspaces.into_iter())
        .filter(|workspace| workspace.live.is_some())
        .flat_map(|workspace| workspace.tabs);
    shown
        .filter(|tab| backs(agent, tab))
        .find_map(|tab| tab.client.map(|client| client.modes).filter(|modes| !modes.is_empty()))
}

/// The server's snapshot under `identity`.
pub(crate) fn snapshot(hub: &Hub, agents: &[Agent], identity: &Identity) -> Snapshot {
    let ids = identity.ids();
    let mut running = Running {
        terminals: hub.terminals().list().into_iter().map(|t| (t.id, t)).collect(),
        agents,
        used_terminals: HashSet::new(),
        used_agents: HashSet::new(),
    };
    let mut snapshot = Snapshot {
        mac: identity.name.clone(),
        app: ide_product::NAME.to_owned(),
        sealed: true,
        device: identity.device,
        prefix: identity.prefix.clone(),
        can: ide_companion::SERVER_CAN.map(str::to_owned).to_vec(),
        ..Snapshot::default()
    };
    let kept = hub.tabs().kept();
    for workspace in &kept.workspaces {
        let id = ids.workspace(&workspace.folder);
        let mut shown = shown_workspace(hub, workspace, &id, identity);
        let sessions = (workspace.tabs.iter()).filter_map(|tab| session(hub, tab, workspace, &id, &ids, &mut running));
        let sessions: Vec<Session> = sessions.collect();
        snapshot.sessions.extend(sessions);
        if let Some(orders) = super::orders::sessions(hub, workspace, &id) {
            shown.orders = true;
            snapshot.sessions.extend(orders);
        }
        snapshot.workspaces.push(shown);
    }
    let folders: Vec<PathBuf> = kept.workspaces.iter().map(|w| w.folder.clone()).collect();
    for (folder, sessions) in orphans(hub, &running, &ids, &folders) {
        let id = ids.workspace(&folder);
        if !snapshot.workspaces.iter().any(|shown| shown.id == id) {
            snapshot.workspaces.push(orphan_workspace(hub, &folder, &id, identity));
        }
        snapshot.sessions.extend(sessions);
    }
    snapshot.accounts = (kept.accounts.clone()).map(|(_, accounts)| ide_companion::Accounts {
        target: ide_companion::Accounts::target_of(&ids.prefix),
        ..accounts
    });
    snapshot
}

fn session(
    hub: &Hub,
    tab: &Tab,
    workspace: &Workspace,
    id: &str,
    ids: &Ids,
    running: &mut Running<'_>,
) -> Option<Session> {
    let client = tab.client.as_ref();
    let mut session = Session {
        id: String::new(),
        workspace: id.to_owned(),
        kind: tab.kind,
        title: tab.title.clone(),
        detail: client.map(|c| c.detail.clone()).unwrap_or_default(),
        status: client.map_or(Status::Idle, |c| c.status),
        agent: tab.agent.clone(),
        finished: client.map_or(0, |c| c.finished),
        thread: (tab.kind == Kind::Agent)
            .then(|| client.and_then(|c| c.thread.clone()))
            .flatten(),
        // The key a tab was opened under names the iPhone's command for a tab it opened, also after a restart.
        command: client.and_then(|c| c.command.clone()).or_else(|| tab.key.clone()),
        tab: tab.kept().then(|| tab.id.clone()),
    };
    match &tab.backing {
        Backing::Terminal(number) if !tab.stopped && running.terminals.contains_key(number) => {
            running.used_terminals.insert(*number);
            let info = running.terminals.get(number)?;
            session.id = ids.terminal(*number);
            if client.is_none() {
                session.title = terminal_title(info);
                session.detail = info.foreground.clone().unwrap_or_default();
                session.status = if info.running { Status::Running } else { Status::Idle };
            }
            Some(session)
        }
        Backing::Agent(_) | Backing::Client if running.agent(tab).is_some() => {
            let agent = running.agent(tab)?;
            let number = agent.id;
            session.id = names::of_agent(hub, ids, agent, Some(tab));
            session.status = view::status(&agent.thread);
            session.agent = Some(agent.thread.agent().to_owned());
            session.finished = session.finished.max(agent.finished);
            session.thread = Some(agent.thread.id().to_string());
            if let Some(command) = hub.companion().opened().command(number) {
                session.command = Some(command);
            }
            if client.is_none() {
                session.detail = ide_agent_host::notices::masked(ide_agent_host::notices::step(&agent.thread));
            }
            if !agent.thread.title().is_empty() {
                session.title = agent.thread.title().to_owned();
            }
            running.used_agents.insert(number);
            Some(session)
        }
        _ => {
            if let Some(client) = client.filter(|_| workspace.live.is_some()) {
                session.id = names::of_client_tab(hub, ids, tab, &client.client);
                return Some(session);
            }
            // Only the client that shows it has it, so it lasts as long as that client; the server's own tab shows
            // before and after what it runs (E442).
            if !tab.kept() {
                return None;
            }
            session.id = names::of_kept_tab(hub, ids, tab);
            Some(session)
        }
    }
}

/// The kept workspace folder `cwd` lies in, the innermost one, else `cwd` itself.
fn home_of(cwd: &Path, kept: &[PathBuf]) -> PathBuf {
    (kept.iter())
        .filter(|folder| cwd.starts_with(folder))
        .max_by_key(|folder| folder.components().count())
        .cloned()
        .unwrap_or_else(|| cwd.to_path_buf())
}

/// The server's terminals and sessions no tab names, by the kept workspace or the folder they run in.
fn orphans(hub: &Hub, running: &Running<'_>, ids: &Ids, kept: &[PathBuf]) -> BTreeMap<PathBuf, Vec<Session>> {
    let mut folders: BTreeMap<PathBuf, Vec<Session>> = BTreeMap::new();
    let mut terminals: Vec<&TerminalInfo> = running.terminals.values().collect();
    terminals.sort_by_key(|terminal| terminal.id);
    for terminal in terminals
        .into_iter()
        .filter(|t| !running.used_terminals.contains(&t.id))
    {
        let folder = home_of(&terminal.cwd, kept);
        folders.entry(folder.clone()).or_default().push(Session {
            id: ids.terminal(terminal.id),
            workspace: ids.workspace(&folder),
            kind: Kind::Terminal,
            title: terminal_title(terminal),
            detail: terminal.foreground.clone().unwrap_or_default(),
            status: if terminal.running {
                Status::Running
            } else {
                Status::Idle
            },
            agent: None,
            finished: 0,
            thread: None,
            command: None,
            tab: None,
        });
    }
    for agent in running.agents.iter().filter(|a| !running.used_agents.contains(&a.id)) {
        let folder = home_of(agent.thread.cwd(), kept);
        folders.entry(folder.clone()).or_default().push(Session {
            id: names::of_agent(hub, ids, agent, None),
            workspace: ids.workspace(&folder),
            kind: Kind::Agent,
            title: agent.thread.title().to_owned(),
            detail: ide_agent_host::notices::masked(ide_agent_host::notices::step(&agent.thread)),
            status: view::status(&agent.thread),
            agent: Some(agent.thread.agent().to_owned()),
            finished: agent.finished,
            thread: Some(agent.thread.id().to_string()),
            command: hub.companion().opened().command(agent.id),
            tab: None,
        });
    }
    folders
}

fn terminal_title(terminal: &TerminalInfo) -> String {
    if terminal.title.is_empty() {
        terminal.name.clone().unwrap_or_else(|| folder_name(&terminal.cwd))
    } else {
        terminal.title.clone()
    }
}

fn shown_workspace(hub: &Hub, workspace: &Workspace, id: &str, identity: &Identity) -> Shown {
    let live = workspace.live.as_ref();
    let runs_untrusted = workspace.runs_untrusted || identity.device == Device::Linux;
    let runs = workspace.trusted || runs_untrusted;
    Shown {
        served: live.and_then(|live| live.served.clone()),
        id: id.to_owned(),
        name: workspace.name.clone(),
        path: workspace.path.clone(),
        mac: identity.name.clone(),
        remote: workspace.remote.clone(),
        agents: match live {
            Some(live) => live.agents.clone(),
            None if runs && workspace.remote.is_none() => super::catalogue::offers(hub),
            None => Vec::new(),
        },
        trusted: workspace.trusted,
        runs_untrusted,
        orders: live.map_or_else(|| super::orders::offered(hub, workspace), |live| live.orders),
        git: match live {
            Some(live) => live.git.clone(),
            None if workspace.remote.is_none() => super::git::summary(hub, &workspace.folder, workspace.trusted),
            None => None,
        },
        ci: match live {
            Some(live) => live.ci.clone(),
            None if workspace.trusted && workspace.remote.is_none() => super::ci::summary(hub, &workspace.folder),
            None => None,
        },
    }
}

/// The workspace of a folder no client reported: on Linux it runs untrusted, as it always did; on a Mac nothing starts
/// there before a client said the user trusts it (E22).
fn orphan_workspace(hub: &Hub, folder: &Path, id: &str, identity: &Identity) -> Shown {
    let linux = identity.device == Device::Linux;
    Shown {
        served: None,
        id: id.to_owned(),
        name: folder_name(folder),
        path: shown(folder),
        mac: identity.name.clone(),
        remote: None,
        agents: if linux {
            super::catalogue::offers(hub)
        } else {
            Vec::new()
        },
        trusted: false,
        runs_untrusted: linux,
        orders: false,
        git: super::git::summary(hub, folder, false),
        ci: None,
    }
}

/// The client and its id of what the iPhone knows as `target`, if a connected client has it open.
pub(crate) fn client_target(hub: &Hub, agents: &[Agent], ids: &Ids, target: &str) -> Option<(u64, String)> {
    target_of(hub, agents, ids, target, false)
}

/// [`client_target`] where the client reports its tabs itself, as one older than protocol 4 does, which opens and
/// closes them (E443); a newer client follows the server's tabs.
pub(crate) fn reporting_target(hub: &Hub, agents: &[Agent], ids: &Ids, target: &str) -> Option<(u64, String)> {
    target_of(hub, agents, ids, target, true)
}

fn target_of(hub: &Hub, agents: &[Agent], ids: &Ids, target: &str, reporting: bool) -> Option<(u64, String)> {
    let kept = hub.tabs().kept();
    for workspace in &kept.workspaces {
        let Some(live) = &workspace.live else { continue };
        if reporting && !live.reports_tabs() {
            continue;
        }
        if ids.workspace(&workspace.folder) == target {
            return Some((live.connection, live.client.clone()));
        }
        for tab in &workspace.tabs {
            let Some(client) = &tab.client else { continue };
            let found = match &tab.backing {
                Backing::Terminal(number) => ids.terminal_of(target) == Some(*number),
                Backing::Agent(_) | Backing::Client => ids
                    .agent_of(target)
                    .is_some_and(|number| agents.iter().any(|a| a.id == number && backs(a, tab))),
            };
            if found || ids.is_client(target, &client.client) {
                return Some((live.connection, client.client.clone()));
            }
        }
    }
    None
}

/// The id the iPhone knows the tab by that a client knows as `client`.
pub(crate) fn shown_id(hub: &Hub, agents: &[Agent], ids: &Ids, client: &str) -> Option<String> {
    let kept = hub.tabs().kept();
    let tab = (kept.workspaces.iter().flat_map(|w| w.tabs.iter()))
        .find(|tab| tab.client.as_ref().is_some_and(|c| c.client == client))?;
    let running = Running {
        terminals: HashMap::new(),
        agents,
        used_terminals: HashSet::new(),
        used_agents: HashSet::new(),
    };
    Some(match &tab.backing {
        Backing::Terminal(number) => ids.terminal(*number),
        Backing::Agent(_) | Backing::Client => match running.agent(tab) {
            Some(agent) => names::of_agent(hub, ids, agent, Some(tab)),
            None => names::of_client_tab(hub, ids, tab, client),
        },
    })
}

/// The kept workspace the iPhone knows as `id`, with whether it is reported by a client.
pub(crate) fn workspace_of(hub: &Hub, ids: &Ids, id: &str) -> Option<Workspace> {
    (hub.tabs().kept().workspaces.into_iter()).find(|workspace| ids.workspace(&workspace.folder) == id)
}

/// Drops the kept tabs whose terminal or session ended.
pub(crate) fn prune(hub: &Hub, agents: &[Agent]) {
    let terminals: HashSet<u64> = hub.terminals().list().into_iter().map(|t| t.id).collect();
    let running = Running {
        terminals: HashMap::new(),
        agents,
        used_terminals: HashSet::new(),
        used_agents: HashSet::new(),
    };
    hub.tabs().prune(|tab| match &tab.backing {
        Backing::Terminal(number) => terminals.contains(number),
        // No sessions at all may be an answer that did not come in time, which must not cost the tabs.
        Backing::Agent(_) => agents.is_empty() || running.agent(tab).is_some(),
        Backing::Client => false,
    });
}

/// Learns the agent's id of each pending session that has one by now, which a client needs to open it.
pub(crate) fn name_pending(hub: &Hub, agents: &[Agent]) {
    let kept = hub.tabs().kept();
    let unnamed = (kept.workspaces.iter().flat_map(|w| w.tabs.iter()))
        .filter(|tab| tab.pending && tab.backing == Backing::Agent(String::new()))
        .filter_map(|tab| tab.session);
    for session in unnamed.collect::<Vec<u64>>() {
        let named = (agents.iter().find(|agent| agent.id == session)).and_then(|agent| agent.thread.session());
        if let Some(named) = named {
            hub.tabs().named(session, named);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
