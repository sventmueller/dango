//! What the Mac does to follow the server's list of a workspace's agent and terminal tabs (docs/phase-30.md, E439),
//! worked out without AppKit: which of its tabs are the server's, which to open and close, which titles and places
//! go which way, and which of its own tabs to register.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use ide_wire::{KnownTab, TabEntry, TabKind, TabList};
use serde::{Deserialize, Serialize};

/// A tab the Mac closed whose close the server has not taken yet, kept on disk until its list lacks the tab, so a
/// close sent while the server was away or that got no answer is sent again (C11).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) struct Closing {
    /// The stand-ins folder of the remote machine whose server keeps the tab, `None` for the app's own server.
    pub(crate) server: Option<PathBuf>,
    pub(crate) workspace: String,
    pub(crate) id: String,
}

/// A Mac tab as the plan knows it, the same while the app runs.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Local {
    /// An agent tab by the id of its thread.
    Agent(String),
    /// A terminal by the number of its view.
    Terminal(u64),
}

/// A Mac tab of the workspace's window, in the window's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) local: Local,
    pub(crate) title: String,
    /// The agent's id of the conversation, once it named one.
    pub(crate) conversation: Option<String>,
    /// The agent, such as `claude`.
    pub(crate) agent: Option<String>,
    /// The server's terminal the view runs.
    pub(crate) terminal: Option<u64>,
    /// Whether the view's program started; one that did not may take a stopped tab of the server.
    pub(crate) started: bool,
}

impl Shown {
    fn kind(&self) -> TabKind {
        match self.local {
            Local::Agent(_) => TabKind::Agent,
            Local::Terminal(_) => TabKind::Terminal,
        }
    }

    /// What registers it, where the server can keep it: an agent it runs from its name with a conversation, or a
    /// terminal that runs in the server.
    fn known(&self, workspace: &str) -> Option<KnownTab> {
        let keeps = match self.local {
            Local::Agent(_) => {
                self.conversation.is_some() && self.agent.as_deref().is_some_and(|agent| SERVED.contains(&agent))
            }
            Local::Terminal(_) => self.terminal.is_some(),
        };
        keeps.then(|| KnownTab {
            workspace: workspace.to_owned(),
            kind: self.kind(),
            title: self.title.clone(),
            agent: self.agent.clone(),
            conversation: self.conversation.clone(),
            session: None,
            terminal: self.terminal,
            launch: None,
            opened_once: match &self.local {
                Local::Agent(thread) => Some(agent_key(thread)),
                Local::Terminal(_) => None,
            },
        })
    }
}

/// The key an agent tab of thread `thread` opens its server tab under, which the restored tab makes again after the
/// app started anew, so an open whose answer was lost binds instead of opening a second tab (F4).
pub(crate) fn agent_key(thread: &str) -> String {
    format!("open-{thread}")
}

/// The agents the server starts from their names (stage 1).
pub(crate) const SERVED: [&str; 3] = ["claude", "codex", "opencode"];

/// What the Mac keeps of the server's tabs between two reads.
#[derive(Debug, Default, Clone)]
pub(crate) struct Kept {
    /// The Mac's tab of each server tab it shows.
    pub(crate) bound: HashMap<String, Local>,
    /// The title of each agent tab both sides agreed on last.
    pub(crate) titles: HashMap<String, String>,
    /// The order of each workspace's tabs as the server gave it last, or as the Mac has them while it could not take
    /// the server's.
    pub(crate) orders: HashMap<String, Vec<String>>,
    /// The server's tabs the Mac opened beside its tab in front, which have not taken their place yet.
    pub(crate) unplaced: HashSet<String>,
    /// The tabs the Mac closed, which it does not open again while their server still lists them.
    pub(crate) closing: HashSet<Closing>,
    /// The Mac's tabs being registered.
    pub(crate) registering: HashSet<Local>,
    /// The key each Mac tab opens its server tab under, made before the first try and kept until the tab is bound, so
    /// a try whose answer did not come is made again under it and the list's tab opened under it binds (F4).
    pub(crate) keys: HashMap<Local, String>,
    /// The generation of each server's kept state as its lists said last, by the server as [`Closing::server`] names
    /// it (C16).
    pub(crate) epochs: HashMap<Option<PathBuf>, String>,
}

impl Kept {
    /// The server's tab `local` shows.
    pub(crate) fn tab_of(&self, local: &Local) -> Option<String> {
        (self.bound.iter())
            .find(|(_, bound)| *bound == local)
            .map(|(id, _)| id.clone())
    }

    /// The key `local` opens its server tab under: the one made for it, else, for an agent tab, its thread's.
    pub(crate) fn key_of(&self, local: &Local) -> Option<String> {
        self.keys.get(local).cloned().or_else(|| match local {
            Local::Agent(thread) => Some(agent_key(thread)),
            Local::Terminal(_) => None,
        })
    }

    /// Whether the Mac closed the tab `id` of `workspace` in `server` and the server has not taken it yet; a tab closed
    /// before any list showed it has no known workspace.
    pub(crate) fn is_closing(&self, server: Option<&Path>, workspace: &str, id: &str) -> bool {
        let of_workspace = |closing: &Closing| closing.workspace.is_empty() || closing.workspace == workspace;
        (self.closing.iter())
            .any(|closing| closing.server.as_deref() == server && closing.id == id && of_workspace(closing))
    }

    /// The closes of `server` to send again as `lists` of it read now: those whose tab a list still shows, and those
    /// whose workspace the Mac did not know (C11).
    pub(crate) fn due_closes(&self, server: Option<&Path>, lists: &[TabList]) -> Vec<Closing> {
        let shows = |closing: &Closing| {
            (lists.iter())
                .any(|list| list.workspace == closing.workspace && list.tabs.iter().any(|tab| tab.id == closing.id))
        };
        (self.closing.iter())
            .filter(|closing| closing.server.as_deref() == server && (closing.workspace.is_empty() || shows(closing)))
            .cloned()
            .collect()
    }

    /// Forgets closes when the matching server and workspace lists the tabs without them.
    pub(crate) fn forget_closed(&mut self, server: Option<&Path>, lists: &[TabList]) -> Vec<Closing> {
        self.remove_closes(|closing| {
            closing.server.as_deref() == server
                && lists
                    .iter()
                    .any(|list| list.workspace == closing.workspace && list.tabs.iter().all(|tab| tab.id != closing.id))
        })
    }

    pub(crate) fn remove_closes(&mut self, remove: impl Fn(&Closing) -> bool) -> Vec<Closing> {
        let mut removed = Vec::new();
        self.closing.retain(|closing| {
            if remove(closing) {
                removed.push(closing.clone());
                false
            } else {
                true
            }
        });
        removed
    }

    /// The workspace whose list showed the server's tab `id` last.
    pub(crate) fn workspace_of(&self, id: &str) -> Option<String> {
        (self.orders.iter())
            .find(|(_, ids)| ids.iter().any(|listed| listed == id))
            .map(|(workspace, _)| workspace.clone())
    }

    /// The Mac's tab the server's tab `id` of `list` belongs beside, and whether after it: the one the server has
    /// closest before it, else the one closest after it.
    pub(crate) fn beside(&self, list: &TabList, id: &str) -> Option<(Local, bool)> {
        let at = list.tabs.iter().position(|entry| entry.id == id)?;
        let shown = |entry: &TabEntry| self.bound.get(&entry.id).cloned();
        let before = list.tabs.iter().take(at).rev().find_map(shown);
        before.map(|local| (local, true)).or_else(|| {
            list.tabs
                .iter()
                .skip(at + 1)
                .find_map(shown)
                .map(|local| (local, false))
        })
    }

    /// The Mac's tabs stand as `list` orders them.
    pub(crate) fn ordered(&mut self, list: &TabList) {
        let ids = list.tabs.iter().map(|entry| entry.id.clone()).collect();
        self.orders.insert(list.workspace.clone(), ids);
    }

    /// Takes in that `server` keeps its state under `epoch` now; whether that is a new generation after one known
    /// before, when the server lost what it kept and its tabs are to be registered anew rather than closed (C16).
    pub(crate) fn new_epoch(&mut self, server: Option<&Path>, epoch: &str) -> bool {
        if epoch.is_empty() {
            return false;
        }
        let before = self.epochs.insert(server.map(Path::to_path_buf), epoch.to_owned());
        before.is_some_and(|before| !before.is_empty() && before != epoch)
    }
}

/// One thing the Mac does to follow the list.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Step {
    /// Its tab `Local` is the server's tab of this id.
    Bind(String, Local),
    /// Opens the server's tab, which the Mac does not show.
    Open(TabEntry),
    /// Closes the Mac's tab, which the server closed.
    Close(Local),
    /// Names the Mac's agent tab as the server does.
    Retitle(Local, String),
    /// Names the server's tab as the Mac does, at the list's revision.
    Rename(String, String, u64),
    /// Puts the Mac's tab, which the server does not keep, on its list.
    Register(Local, KnownTab),
    /// Orders the Mac's tabs as the server does.
    Reorder(Vec<Local>),
    /// Moves the server's tab to the place among its tabs the Mac has it at, at the list's revision.
    Move(String, usize, u64),
}

/// What the Mac does to follow `list` of `server` with `shown`, its tabs of that workspace in the window's order;
/// `kept` learns the bindings, titles and order the steps settle.
pub(crate) fn plan(list: &TabList, server: Option<&Path>, shown: &[Shown], kept: &mut Kept) -> Vec<Step> {
    let mut steps = Vec::new();
    let listed: HashSet<&str> = list.tabs.iter().map(|tab| tab.id.as_str()).collect();
    let on_mac: HashSet<&Local> = shown.iter().map(|tab| &tab.local).collect();
    let mut gone = Vec::new();
    for entry in &list.tabs {
        if let Some(local) = kept.bound.get(&entry.id)
            && !on_mac.contains(local)
        {
            gone.push(entry.id.clone());
        }
    }
    for id in gone {
        kept.bound.remove(&id);
        kept.titles.remove(&id);
    }
    let own: Vec<String> = (kept.bound.keys())
        .filter(|id| !listed.contains(id.as_str()))
        .cloned()
        .collect();
    let owned_by_workspace: HashSet<&Local> = shown.iter().map(|tab| &tab.local).collect();
    for id in own {
        if let Some(local) = kept
            .bound
            .get(&id)
            .filter(|local| owned_by_workspace.contains(local))
            .cloned()
        {
            kept.bound.remove(&id);
            kept.titles.remove(&id);
            steps.push(Step::Close(local));
        }
    }
    let fresh = bind(list, shown, kept, &mut steps);
    for entry in &list.tabs {
        let known = !matches!(entry.kind, TabKind::Unknown(_));
        if known && !kept.bound.contains_key(&entry.id) && !kept.is_closing(server, &list.workspace, &entry.id) {
            kept.unplaced.insert(entry.id.clone());
            steps.push(Step::Open(entry.clone()));
        }
    }
    let closed: Vec<Local> = (steps.iter())
        .filter_map(|step| match step {
            Step::Close(local) => Some(local.clone()),
            _ => None,
        })
        .collect();
    for tab in shown.iter().filter(|tab| !closed.contains(&tab.local)) {
        let free = kept.tab_of(&tab.local).is_none() && !kept.registering.contains(&tab.local);
        if let Some(known) = tab.known(&list.workspace).filter(|_| free) {
            steps.push(Step::Register(tab.local.clone(), known));
        }
    }
    titles(list, shown, kept, &fresh, &mut steps);
    order(list, shown, kept, &mut steps);
    steps
}

/// Whether the server runs the terminal `tab` showed; a restored view keeps the number of one the server lost.
fn runs_there(list: &TabList, tab: &Shown) -> bool {
    tab.terminal
        .is_some_and(|terminal| (list.tabs.iter()).any(|entry| entry.terminal == Some(terminal)))
}

/// Binds the Mac's tabs the server has by the key the Mac opened them under (F4), the same conversation or terminal,
/// and pairs restored terminals that did not start yet with the server's stopped ones, in order, so neither side
/// doubles them (R162). A tab bound here takes the server's title, which may have changed while the Mac was away
/// (C21); the ids bound.
fn bind(list: &TabList, shown: &[Shown], kept: &mut Kept, steps: &mut Vec<Step>) -> HashSet<String> {
    let mut fresh = HashSet::new();
    for entry in &list.tabs {
        if kept.bound.contains_key(&entry.id) {
            continue;
        }
        let free = |tab: &&Shown| kept.tab_of(&tab.local).is_none();
        let keyed = (entry.once.as_ref())
            .and_then(|key| (shown.iter().filter(free)).find(|tab| kept.key_of(&tab.local).as_ref() == Some(key)));
        let same = keyed.or_else(|| {
            shown.iter().filter(free).find(|tab| match tab.local {
                Local::Agent(_) => {
                    entry.kind == TabKind::Agent
                        && entry.conversation.is_some()
                        && tab.conversation == entry.conversation
                }
                Local::Terminal(_) => {
                    entry.kind == TabKind::Terminal && entry.terminal.is_some() && tab.terminal == entry.terminal
                }
            })
        });
        let paired = same.or_else(|| {
            (entry.kind == TabKind::Terminal && !entry.runs())
                .then(|| {
                    (shown.iter().filter(free))
                        .find(|tab| matches!(tab.local, Local::Terminal(_)) && !tab.started && !runs_there(list, tab))
                })
                .flatten()
        });
        if let Some(tab) = paired {
            kept.keys.remove(&tab.local);
            kept.bound.insert(entry.id.clone(), tab.local.clone());
            kept.titles.insert(entry.id.clone(), entry.title.clone());
            steps.push(Step::Bind(entry.id.clone(), tab.local.clone()));
            if entry.kind == TabKind::Agent && tab.title != entry.title && !entry.title.trim().is_empty() {
                steps.push(Step::Retitle(tab.local.clone(), entry.title.clone()));
            }
            fresh.insert(entry.id.clone());
        }
    }
    fresh
}

/// The titles of the agent tabs: one the server changed since the last agreement goes to the Mac, else one the Mac
/// changed since goes to the server; a tab just bound took the server's. A terminal's title is what its shell says on
/// the Mac.
fn titles(list: &TabList, shown: &[Shown], kept: &mut Kept, fresh: &HashSet<String>, steps: &mut Vec<Step>) {
    for entry in (list.tabs.iter()).filter(|entry| entry.kind == TabKind::Agent && !fresh.contains(&entry.id)) {
        let Some(local) = kept.bound.get(&entry.id).cloned() else {
            continue;
        };
        let Some(tab) = shown.iter().find(|tab| tab.local == local) else {
            continue;
        };
        let agreed = kept.titles.get(&entry.id).cloned();
        if agreed.as_deref() != Some(entry.title.as_str()) {
            kept.titles.insert(entry.id.clone(), entry.title.clone());
            if tab.title != entry.title {
                steps.push(Step::Retitle(local, entry.title.clone()));
            }
        } else if tab.title != entry.title && !tab.title.trim().is_empty() {
            steps.push(Step::Rename(entry.id.clone(), tab.title.clone(), list.revision));
        }
    }
}

/// The places of the tabs both sides show: where the Mac kept the order the server gave last, the server's new one
/// goes to the Mac; where the Mac moved one, the first out of place goes to the server.
fn order(list: &TabList, shown: &[Shown], kept: &mut Kept, steps: &mut Vec<Step>) {
    let server: Vec<&str> = (list.tabs.iter())
        .map(|entry| entry.id.as_str())
        .filter(|id| kept.bound.contains_key(*id))
        .collect();
    let mac: Vec<&str> = (shown.iter())
        .filter_map(|tab| kept.bound.iter().find(|(_, local)| **local == tab.local))
        .map(|(id, _)| id.as_str())
        .filter(|id| server.contains(id))
        .collect();
    let ids = |entries: &[TabEntry]| entries.iter().map(|entry| entry.id.clone()).collect();
    let before = kept.orders.insert(list.workspace.clone(), ids(&list.tabs));
    if server == mac {
        kept.unplaced.retain(|id| !mac.contains(&id.as_str()));
        return;
    }
    let mac_kept = match &before {
        None => true,
        Some(before) => {
            let was: Vec<&str> = (before.iter().map(String::as_str))
                .filter(|id| mac.contains(id) && !kept.unplaced.contains(*id))
                .collect();
            let now: Vec<&str> = mac.iter().copied().filter(|id| was.contains(id)).collect();
            was == now
        }
    };
    kept.unplaced.retain(|id| !mac.contains(&id.as_str()));
    if mac_kept {
        let locals = (server.iter()).filter_map(|id| kept.bound.get(*id).cloned()).collect();
        steps.push(Step::Reorder(locals));
        // Until the window took the order, the Mac's own must not read as one the user made, which would go back to
        // the server.
        let others = (list.tabs.iter())
            .map(|entry| entry.id.as_str())
            .filter(|id| !mac.contains(id));
        let own = mac.iter().copied().chain(others).map(str::to_owned).collect();
        kept.orders.insert(list.workspace.clone(), own);
        return;
    }
    let Some(at) = (0..mac.len()).find(|at| mac.get(*at) != server.get(*at)) else {
        return;
    };
    let (Some(moved), Some(instead)) = (mac.get(at), server.get(at)) else {
        return;
    };
    if let Some(to) = list.tabs.iter().position(|entry| entry.id == *instead) {
        steps.push(Step::Move((*moved).to_owned(), to, list.revision));
    }
}

#[cfg(test)]
mod tests;
