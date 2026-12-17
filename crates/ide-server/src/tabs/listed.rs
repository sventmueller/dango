//! The agent and terminal tabs the server keeps per workspace (docs/phase-30.md, E436): their ids, order and revision,
//! as clients list, name, order and register them, and how a report of a client takes them in (E443).

use ide_companion::{Backing, Kind};
use ide_core::LockRepairing;
use ide_wire::{KnownTab, TabEntry, TabKind, TabList};

use super::owned::Refusal;
use super::{KEPT_LOCK, Kept, Start, Tab, Tabs, Workspace};

impl Tab {
    /// A tab of the server's own, opened in a workspace before what it runs started; it waits for an older client to
    /// adopt it (E443).
    pub(crate) fn kept_new(kind: Kind, title: &str, agent: Option<String>, start: Option<Start>) -> Tab {
        let backing = match kind {
            Kind::Terminal => Backing::Terminal(0),
            Kind::Agent | Kind::Order => Backing::Agent(String::new()),
        };
        Tab {
            id: super::owned::new_id(),
            stopped: true,
            start,
            ..Tab::pending(kind, title, backing, agent, None)
        }
    }

    /// The agent's id of its conversation, once known.
    pub(crate) fn conversation(&self) -> Option<&str> {
        match &self.backing {
            Backing::Agent(conversation) if !conversation.is_empty() => Some(conversation),
            _ => None,
        }
    }

    /// The server's terminal it shows while that runs.
    pub(crate) fn terminal(&self) -> Option<u64> {
        match self.backing {
            Backing::Terminal(id) if !self.stopped => Some(id),
            _ => None,
        }
    }
}

/// The tab as clients list it, in `workspace`.
pub(crate) fn entry(workspace: &Workspace, tab: &Tab) -> TabEntry {
    TabEntry {
        id: tab.id.clone(),
        kind: match tab.kind {
            Kind::Terminal => TabKind::Terminal,
            Kind::Agent | Kind::Order => TabKind::Agent,
        },
        title: tab.title.clone(),
        agent: tab.agent.clone(),
        conversation: tab.conversation().map(str::to_owned),
        session: tab.session.filter(|_| !tab.stopped),
        terminal: tab.terminal(),
        trusted: workspace.trusted,
        key: tab.key.clone(),
    }
}

/// The tabs of `workspace` as clients list them, in the state of generation `epoch`.
pub(crate) fn list_of(workspace: &Workspace, epoch: &str) -> TabList {
    TabList {
        workspace: workspace.id.clone(),
        revision: workspace.tab_revision,
        tabs: (workspace.tabs.iter().filter(|tab| tab.kept()))
            .map(|tab| entry(workspace, tab))
            .collect(),
        reported: workspace.live.as_ref().is_some_and(super::Live::reports_tabs),
        epoch: epoch.to_owned(),
    }
}

/// Raises the tab revision of each workspace of the list whose tabs changed from `before`, and gives each with its new
/// revision; a new workspace without tabs is no change.
pub(super) fn count_changes(before: &Kept, after: &mut Kept) -> Vec<(String, u64)> {
    let mut changed = Vec::new();
    for workspace in after.workspaces.iter_mut().filter(|w| w.owned()) {
        let now = list_of(workspace, "");
        let was = (before.workspaces.iter())
            .find(|w| w.id == workspace.id)
            .map(|w| list_of(w, ""));
        let differs = match was {
            Some(was) => (was.tabs, was.reported) != (now.tabs, now.reported),
            None => !now.tabs.is_empty(),
        };
        if differs {
            workspace.tab_revision += 1;
            changed.push((workspace.id.clone(), workspace.tab_revision));
        }
    }
    changed
}

/// Where place `place` among the server's tabs of `workspace` lies in all its tabs; behind the last of them when
/// `None` or past the end.
pub(super) fn index_of_place(workspace: &Workspace, place: Option<usize>) -> usize {
    let kept: Vec<usize> = (workspace.tabs.iter().enumerate())
        .filter(|(_, tab)| tab.kept())
        .map(|(at, _)| at)
        .collect();
    match place.and_then(|place| kept.get(place)) {
        Some(at) => *at,
        None => kept.last().map_or(workspace.tabs.len(), |last| last + 1),
    }
}

/// The tabs of a workspace once a client of `protocol` reported `reported`, each with the server's id it names: a
/// reported tab the server keeps gains what the client says of it. A client older than protocol 4 orders them and
/// closed those it showed and no longer reports, as before; the server's tabs no client showed stay (E443). For a
/// newer client the server's tabs stay as they are, in their order, followed by what only the client has.
pub(super) fn merged(mut known: Vec<Tab>, reported: Vec<(Option<String>, Tab)>, protocol: u32) -> Vec<Tab> {
    let older = protocol < ide_wire::TABS_PROTOCOL;
    let mut shown: Vec<Tab> = Vec::new();
    let mut matched: Vec<String> = Vec::new();
    for (id, mut tab) in reported {
        let found = (known.iter()).position(|k| id.as_deref().is_some_and(|id| k.id == id) || k.same(&tab));
        let Some(at) = found else {
            shown.push(tab);
            continue;
        };
        let Some(known_tab) = known.get_mut(at) else {
            continue;
        };
        if known_tab.kept() {
            if older {
                // A client older than protocol 4 names its tabs itself and the server never hears a rename of it.
                known_tab.title = tab.title;
            }
            known_tab.client = tab.client;
            known_tab.pending = false;
            matched.push(known_tab.id.clone());
            if older {
                shown.push(known.remove(at));
            }
        } else {
            tab.session = known.remove(at).session;
            shown.push(tab);
        }
    }
    if older {
        shown.extend((known.into_iter()).filter(|tab| tab.pending || (tab.kept() && tab.client.is_none())));
        return shown;
    }
    let mut tabs: Vec<Tab> = (known.into_iter())
        .filter(|tab| tab.kept() || tab.pending)
        .map(|mut tab| {
            if !matched.contains(&tab.id) {
                tab.client = None;
            }
            tab
        })
        .collect();
    tabs.extend(shown);
    tabs
}

impl Tabs {
    /// The tabs of workspace `workspace` of the list, of each when `None`.
    pub(crate) fn tab_lists(&self, workspace: Option<&str>) -> Result<Vec<TabList>, Refusal> {
        let kept = self.kept();
        let lists: Vec<TabList> = (kept.workspaces.iter())
            .filter(|w| w.owned() && workspace.is_none_or(|id| w.id == id))
            .map(|w| list_of(w, &kept.epoch))
            .collect();
        if workspace.is_some() && lists.is_empty() {
            return Err(Refusal::Unknown);
        }
        Ok(lists)
    }

    /// The server's tab `id` with the workspace it is in.
    pub(crate) fn tab(&self, id: &str) -> Option<(Workspace, Tab)> {
        let kept = self.kept();
        (kept.workspaces.into_iter()).find_map(|workspace| {
            let tab = workspace.tabs.iter().find(|tab| tab.kept() && tab.id == id)?.clone();
            Some((workspace, tab))
        })
    }

    /// The server's tab `id` as clients list it.
    pub(crate) fn entry_of(&self, id: &str) -> Option<TabEntry> {
        self.tab(id).map(|(workspace, tab)| entry(&workspace, &tab))
    }

    /// Takes the server's tab `id` off its workspace, as a client closed it, and gives it; its open's key is
    /// remembered as closed. `None` when it is gone already or the change could not be kept.
    pub(crate) fn take_tab(&self, id: &str) -> Option<Tab> {
        self.taken(id, true)
    }

    /// Takes the server's tab `id` off its workspace as it did not start, so its open may come again.
    pub(crate) fn discard_tab(&self, id: &str) -> Option<Tab> {
        self.taken(id, false)
    }

    fn taken(&self, id: &str, closed: bool) -> Option<Tab> {
        let taken = self.commit(|kept| {
            let taken = kept.workspaces.iter_mut().find_map(|workspace| {
                let at = workspace.tabs.iter().position(|tab| tab.kept() && tab.id == id)?;
                Some(workspace.tabs.remove(at))
            });
            kept.workspaces.retain(Workspace::stays);
            if closed && let Some(key) = taken.as_ref().and_then(|tab| tab.key.clone()) {
                remember_closed(kept, key);
            }
            Ok(taken)
        });
        taken.ok().flatten()
    }

    /// Changes the server's tab `id` with `change`, as long as its workspace's tabs are still at `revision`.
    fn change_tab(
        &self,
        id: &str,
        revision: u64,
        change: impl FnOnce(&mut Workspace, usize) -> Result<(), Refusal>,
    ) -> Result<(), Refusal> {
        self.commit(|kept| {
            let workspace = (kept.workspaces.iter_mut())
                .find(|w| w.tabs.iter().any(|tab| tab.kept() && tab.id == id))
                .ok_or(Refusal::Unknown)?;
            if workspace.tab_revision != revision {
                return Err(Refusal::Stale(workspace.tab_revision));
            }
            let at = (workspace.tabs.iter())
                .position(|tab| tab.kept() && tab.id == id)
                .ok_or(Refusal::Unknown)?;
            change(workspace, at)
        })
    }

    /// Names the server's tab `id` anew, as long as its workspace's tabs are still at `revision`.
    pub(crate) fn rename_tab(&self, id: &str, title: &str, revision: u64) -> Result<(), Refusal> {
        let title = title.trim();
        if title.is_empty() {
            return Err(Refusal::Refused("a tab needs a title".into()));
        }
        self.change_tab(id, revision, |workspace, at| {
            if let Some(tab) = workspace.tabs.get_mut(at) {
                tab.title = title.to_owned();
            }
            Ok(())
        })
    }

    /// Puts the server's tab `id` at place `to` among its workspace's tabs, as long as they are still at `revision`.
    pub(crate) fn move_tab(&self, id: &str, to: usize, revision: u64) -> Result<(), Refusal> {
        self.change_tab(id, revision, |workspace, at| {
            let moving = workspace.tabs.remove(at);
            let place = index_of_place(workspace, Some(to));
            workspace.tabs.insert(place, moving);
            Ok(())
        })
    }

    /// Records that the server's tab `id` runs on `backing`, its agent session being `session`, and gives it as
    /// clients list it.
    pub(crate) fn started(
        &self,
        id: &str,
        backing: Backing,
        session: Option<u64>,
        start: Option<Start>,
    ) -> Option<TabEntry> {
        self.change(|kept| {
            let workspace =
                (kept.workspaces.iter_mut()).find(|w| w.tabs.iter().any(|tab| tab.kept() && tab.id == id))?;
            let tab = workspace.tabs.iter_mut().find(|tab| tab.kept() && tab.id == id)?;
            tab.backing = backing;
            tab.session = session;
            tab.stopped = false;
            if start.is_some() {
                tab.start = start;
            }
            let tab = tab.clone();
            Some(entry(workspace, &tab))
        })
    }

    /// Keeps `start` as what starts the server's tab of agent session `session` again, as its agent confirmed the
    /// model, effort and mode it runs with (F9).
    pub(crate) fn set_start_of_session(&self, session: u64, start: serde_json::Value) {
        self.change(|kept| {
            let tabs = kept.workspaces.iter_mut().flat_map(|w| w.tabs.iter_mut());
            for tab in tabs.filter(|tab| tab.kept() && tab.session == Some(session) && !tab.stopped) {
                tab.start = Some(Start::Agent(start.clone()));
            }
        });
    }

    /// Marks the server's tabs of terminal `terminal`, whose program ended, as stopped.
    pub(crate) fn terminal_ended(&self, terminal: u64) {
        let shown = {
            let kept = self.kept.lock_repairing(KEPT_LOCK, |_| {});
            (kept.workspaces.iter().flat_map(|w| w.tabs.iter()))
                .any(|tab| tab.kept() && tab.terminal() == Some(terminal))
        };
        if !shown {
            return;
        }
        self.change(|kept| {
            let tabs = kept.workspaces.iter_mut().flat_map(|w| w.tabs.iter_mut());
            for tab in tabs.filter(|tab| tab.kept() && tab.terminal() == Some(terminal)) {
                tab.stopped = true;
            }
        });
    }

    /// Marks the server's tabs of agent session `session`, which a client ended, as stopped, so starting such a tab
    /// starts it anew instead of naming the ended session.
    pub(crate) fn session_ended(&self, session: u64) {
        let shown = {
            let kept = self.kept.lock_repairing(KEPT_LOCK, |_| {});
            (kept.workspaces.iter().flat_map(|w| w.tabs.iter())).any(|tab| tab.kept() && tab.session == Some(session))
        };
        if !shown {
            return;
        }
        self.change(|kept| {
            let tabs = kept.workspaces.iter_mut().flat_map(|w| w.tabs.iter_mut());
            for tab in tabs.filter(|tab| tab.kept() && tab.session == Some(session)) {
                tab.session = None;
                tab.stopped = true;
            }
        });
    }

    /// Puts the tab a client opened without the server on the list of workspace `known.workspace`, or gives the one
    /// the server has of the same session, terminal or conversation (R162); `start` starts it again after a restart.
    pub(crate) fn register(&self, known: KnownTab, start: Option<Start>) -> Result<TabEntry, Refusal> {
        self.commit(|kept| {
            let workspace = (kept.workspaces.iter_mut())
                .find(|w| w.owned() && w.id == known.workspace)
                .ok_or(Refusal::Unknown)?;
            let keyed = |tab: &Tab| tab.kept() && known.key.is_some() && tab.key == known.key;
            let found = (workspace.tabs.iter().position(keyed))
                .or_else(|| workspace.tabs.iter().position(|tab| registered_as(tab, &known)));
            let at = match found {
                Some(at) => at,
                None => {
                    workspace
                        .tabs
                        .push(Tab::kept_new(kind_of(known.kind), &known.title, None, None));
                    workspace.tabs.len() - 1
                }
            };
            let tab = workspace.tabs.get_mut(at).ok_or(Refusal::Unknown)?;
            take_known(tab, known, start);
            let tab = tab.clone();
            Ok(entry(workspace, &tab))
        })
    }
}

/// How long and how many keys of closed tabs' opens are remembered: longer than a client retries an open.
const CLOSED_FOR_SECS: u64 = 7 * 24 * 60 * 60;
const CLOSED_AT_MOST: usize = 1024;

/// Remembers that the tab the open of `key` made was closed, forgetting keys past their time or beyond the count.
fn remember_closed(kept: &mut Kept, key: String) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    kept.closed.retain(|_, at| now.saturating_sub(*at) < CLOSED_FOR_SECS);
    while kept.closed.len() >= CLOSED_AT_MOST {
        let oldest = (kept.closed.iter())
            .min_by_key(|(_, at)| **at)
            .map(|(key, _)| key.clone());
        let Some(oldest) = oldest else { break };
        kept.closed.remove(&oldest);
    }
    kept.closed.insert(key, now);
}

fn kind_of(kind: TabKind) -> Kind {
    match kind {
        TabKind::Agent => Kind::Agent,
        TabKind::Terminal => Kind::Terminal,
    }
}

/// Whether `tab` is the one `known` registers: the same running terminal, session or conversation.
fn registered_as(tab: &Tab, known: &KnownTab) -> bool {
    if tab.kind != kind_of(known.kind) {
        return false;
    }
    let terminal = known.terminal.is_some()
        && !tab.stopped
        && tab.backing == Backing::Terminal(known.terminal.unwrap_or_default());
    let session = known.session.is_some() && tab.session == known.session;
    let conversation = known.conversation.is_some() && tab.conversation() == known.conversation.as_deref();
    terminal || session || conversation
}

/// Takes what a client registers into `tab`, which the server keeps from now on and the client shows.
fn take_known(tab: &mut Tab, known: KnownTab, start: Option<Start>) {
    if !tab.kept() {
        tab.id = super::owned::new_id();
    }
    tab.pending = false;
    if tab.agent.is_none() {
        tab.agent = known.agent;
    }
    if tab.start.is_none() {
        tab.start = start;
    }
    if tab.key.is_none() {
        tab.key = known.key;
    }
    if let Some(terminal) = known.terminal {
        tab.backing = Backing::Terminal(terminal);
        tab.stopped = false;
    }
    if let Some(conversation) = known.conversation.filter(|c| !c.is_empty())
        && tab.conversation().is_none()
    {
        tab.backing = Backing::Agent(conversation);
    }
    if let Some(session) = known.session {
        tab.session = Some(session);
        tab.stopped = false;
    }
}

#[cfg(test)]
mod tests;
