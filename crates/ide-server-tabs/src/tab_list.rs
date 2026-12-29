//! The agent and terminal tabs the server keeps per workspace (docs/phase-30.md, E436): their ids, order and revision,
//! as clients list, name, order and register them, and how a report of a client takes them in.

use std::path::Path;

use ide_companion::{Backing, Kind};
use ide_core::LockRepairing;
use ide_core::explain::Explained;
use ide_thread::actor::Actor;
use ide_wire::{KnownTab, TabEntry, TabKind, TabList};

pub use crate::entries::{list_of, tab_entry as entry};
use crate::kept::{Closed, Kept, Start, Tab, Workspace, folder_name, new_id};
use crate::store::{KEPT_LOCK, Refusal, Tabs};

/// Where place `place` among the server's tabs of `workspace` lies in all its tabs; behind the last of them when
/// `None` or past the end.
fn index_of_place(workspace: &Workspace, place: Option<usize>) -> usize {
    let kept: Vec<usize> = (workspace.tabs.iter().enumerate())
        .filter(|(_, tab)| tab.kept())
        .map(|(at, _)| at)
        .collect();
    match place.and_then(|place| kept.get(place)) {
        Some(at) => *at,
        None => kept.last().map_or(workspace.tabs.len(), |last| last + 1),
    }
}

/// The tabs of a workspace once a client reported `reported`, each with the server's id it names: the server's tabs
/// stay as they are, in their order, and gain what the client says of them, followed by what only the client has.
pub(crate) fn merged(mut known: Vec<Tab>, reported: Vec<(Option<String>, Tab)>) -> Vec<Tab> {
    let mut own: Vec<Tab> = Vec::new();
    let mut matched: Vec<String> = Vec::new();
    for (id, mut tab) in reported {
        let found = (known.iter()).position(|k| id.as_deref().is_some_and(|id| k.id == id) || k.same(&tab));
        let Some(at) = found else {
            own.push(tab);
            continue;
        };
        let Some(known_tab) = known.get_mut(at) else {
            continue;
        };
        if known_tab.kept() {
            known_tab.client = tab.client;
            matched.push(known_tab.id.clone());
        } else {
            tab.session = known.remove(at).session;
            own.push(tab);
        }
    }
    let mut tabs: Vec<Tab> = (known.into_iter())
        .filter(Tab::kept)
        .map(|mut tab| {
            if !matched.contains(&tab.id) {
                tab.client = None;
            }
            tab
        })
        .collect();
    tabs.extend(own);
    tabs
}

/// What [`Tabs::insert`] did with a tab, by the tab's id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inserted {
    New(String),
    /// A tab of the same key was there already.
    Existing(String),
}

fn by_key(kept: &Kept, key: &str) -> Option<String> {
    (kept.workspaces.iter().flat_map(|w| w.tabs.iter()))
        .find(|tab| tab.kept() && tab.key.as_deref() == Some(key))
        .map(|tab| tab.id.clone())
}

impl Tabs {
    /// Adds `tab`, which the server opened in `folder` for the iPhone, to the workspace of that folder, one of the list
    /// before a passing one.
    #[cfg(any(test, feature = "testing"))]
    pub fn opened(&self, folder: &Path, tab: Tab) {
        let _ = self.insert(folder, tab, None);
    }

    /// Adds `tab` at place `at` among the tabs of the workspace of `folder`, one of the list before a passing one,
    /// once that is saved. A tab of the same key is not added again but given; one whose key's tab was closed is
    /// refused, so a late repeat of its open does not bring it back.
    pub fn insert(&self, folder: &Path, tab: Tab, place: Option<usize>) -> Result<Inserted, Explained> {
        if self.is_apart(folder) {
            return Err(Explained(crate::set_apart().to_owned()));
        }
        let inserted = self.commit(|kept| {
            if let Some(key) = &tab.key {
                if let Some(id) = by_key(kept, key) {
                    return Ok(Inserted::Existing(id));
                }
                if kept.closed.contains_key(key) {
                    return Err(Refusal::Unknown);
                }
            }
            let on_list = kept.workspaces.iter().position(|w| w.owned() && w.folder == folder);
            let at = match on_list.or_else(|| kept.workspaces.iter().position(|w| w.folder == folder)) {
                Some(at) => at,
                None => {
                    kept.workspaces.push(Workspace {
                        folder: folder.to_path_buf(),
                        name: folder_name(folder),
                        path: folder.display().to_string(),
                        ..Workspace::default()
                    });
                    kept.workspaces.len() - 1
                }
            };
            let workspace = kept.workspaces.get_mut(at).ok_or(Refusal::Unknown)?;
            let place = index_of_place(workspace, place);
            let id = tab.id.clone();
            workspace.tabs.insert(place, tab);
            Ok(Inserted::New(id))
        });
        inserted.map_err(|refusal| match refusal {
            Refusal::Refused(why) => Explained(why),
            Refusal::Unknown | Refusal::Stale(_) => {
                Explained(splat_i18n::t("Die Sitzung gibt es auf dem Server nicht mehr.").to_owned())
            }
        })
    }

    /// The id of the server's tab the open of `key` made, while it is there.
    pub fn by_key(&self, key: &str) -> Option<String> {
        by_key(&self.kept.lock_repairing(KEPT_LOCK, |_| {}), key)
    }

    /// Learns the agent's id of the session `session`, which a client needs to open it.
    pub fn named(&self, session: u64, agent_session: &str) {
        let named = Backing::Agent(agent_session.to_owned());
        let unnamed = {
            let kept = self.kept.lock_repairing(KEPT_LOCK, |_| {});
            (kept.workspaces.iter().flat_map(|w| w.tabs.iter()))
                .any(|tab| tab.session == Some(session) && tab.backing != named)
        };
        if !unnamed {
            return;
        }
        self.change_soon(|kept| {
            let tabs = kept.workspaces.iter_mut().flat_map(|w| w.tabs.iter_mut());
            for tab in tabs.filter(|tab| tab.session == Some(session)) {
                tab.backing = named.clone();
            }
        });
    }

    /// Drops the tabs whose terminal or session ended, `alive` tells; the server's own stay, marked as stopped.
    pub fn prune(&self, alive: impl Fn(&Tab) -> bool) {
        self.change(|kept| {
            for workspace in &mut kept.workspaces {
                for tab in workspace.tabs.iter_mut().filter(|tab| tab.kept() && !tab.stopped) {
                    if !alive(tab) {
                        tab.stopped = true;
                        tab.session = None;
                    }
                }
                workspace
                    .tabs
                    .retain(|tab| tab.kept() || tab.client.is_some() || alive(tab));
            }
            kept.workspaces.retain(Workspace::stays);
        });
    }

    /// Takes out the tab `which` finds, as `by` closed it on the iPhone, so its open's key opens no other.
    pub fn close(&self, which: impl Fn(&Tab) -> bool, by: &Actor) {
        self.change(|kept| {
            let mut keys = Vec::new();
            for workspace in &mut kept.workspaces {
                keys.extend(
                    workspace
                        .tabs
                        .extract_if(.., |tab| which(tab))
                        .filter_map(|tab| tab.key),
                );
            }
            for key in keys {
                remember_closed(kept, key, by.clone());
            }
            kept.workspaces.retain(Workspace::stays);
        });
    }

    /// The tabs of workspace `workspace` of the list, of each when `None`.
    pub fn tab_lists(&self, workspace: Option<&str>) -> Result<Vec<TabList>, Refusal> {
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

    pub fn tab(&self, id: &str) -> Option<(Workspace, Tab)> {
        let kept = self.kept();
        (kept.workspaces.into_iter()).find_map(|workspace| {
            let tab = workspace.tabs.iter().find(|tab| tab.kept() && tab.id == id)?.clone();
            Some((workspace, tab))
        })
    }

    pub fn entry_of(&self, id: &str) -> Option<TabEntry> {
        self.tab(id).map(|(workspace, tab)| entry(&workspace, &tab))
    }

    /// Takes the server's tab `id` off its workspace, as `by` closed it, and gives it; its open's key is remembered as
    /// closed. `None` when it is gone already, and a refusal when the change could not be kept.
    pub fn take_tab(&self, id: &str, by: &Actor) -> Result<Option<Tab>, Refusal> {
        self.taken(id, Some(by))
    }

    /// Takes the server's tab `id` off its workspace as it did not start, so its open may come again.
    pub fn discard_tab(&self, id: &str) -> Option<Tab> {
        self.taken(id, None).ok().flatten()
    }

    fn taken(&self, id: &str, closed: Option<&Actor>) -> Result<Option<Tab>, Refusal> {
        self.commit(|kept| {
            let taken = kept.workspaces.iter_mut().find_map(|workspace| {
                let at = workspace.tabs.iter().position(|tab| tab.kept() && tab.id == id)?;
                Some(workspace.tabs.remove(at))
            });
            kept.workspaces.retain(Workspace::stays);
            if let Some(by) = closed
                && let Some(key) = taken.as_ref().and_then(|tab| tab.key.clone())
            {
                remember_closed(kept, key, by.clone());
            }
            Ok(taken)
        })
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

    /// Names the server's tab `id` anew for `by`, as long as its workspace's tabs are still at `revision`.
    pub fn rename_tab(&self, id: &str, title: &str, revision: u64, by: &Actor) -> Result<(), Refusal> {
        let title = title.trim();
        if title.is_empty() {
            return Err(Refusal::Refused("a tab needs a title".into()));
        }
        self.change_tab(id, revision, |workspace, at| {
            if let Some(tab) = workspace.tabs.get_mut(at) {
                tab.title = title.to_owned();
                tab.changed_by = Some(by.clone());
            }
            Ok(())
        })
    }

    /// Puts the server's tab `id` at place `to` among its workspace's tabs for `by`, as long as they are still at
    /// `revision`.
    pub fn move_tab(&self, id: &str, to: usize, revision: u64, by: &Actor) -> Result<(), Refusal> {
        self.change_tab(id, revision, |workspace, at| {
            let mut moving = workspace.tabs.remove(at);
            moving.changed_by = Some(by.clone());
            let place = index_of_place(workspace, Some(to));
            workspace.tabs.insert(place, moving);
            Ok(())
        })
    }

    /// Records that `by` started the server's tab `id`, which runs on `backing`, its agent session being `session`, and
    /// gives it as clients list it.
    pub fn started(
        &self,
        id: &str,
        backing: Backing,
        session: Option<u64>,
        start: Option<Start>,
        by: &Actor,
    ) -> Option<TabEntry> {
        self.change(|kept| {
            let workspace =
                (kept.workspaces.iter_mut()).find(|w| w.tabs.iter().any(|tab| tab.kept() && tab.id == id))?;
            let tab = workspace.tabs.iter_mut().find(|tab| tab.kept() && tab.id == id)?;
            tab.backing = backing;
            tab.session = session;
            tab.stopped = false;
            tab.changed_by = Some(by.clone());
            if start.is_some() {
                tab.start = start;
            }
            let tab = tab.clone();
            Some(entry(workspace, &tab))
        })
    }

    /// Keeps `start` as what starts the server's tab of agent session `session` again, as its agent confirmed the
    /// model, effort and mode it runs with.
    pub fn set_start_of_session(&self, session: u64, start: serde_json::Value) {
        self.change_soon(|kept| {
            let tabs = kept.workspaces.iter_mut().flat_map(|w| w.tabs.iter_mut());
            for tab in tabs.filter(|tab| tab.kept() && tab.session == Some(session) && !tab.stopped) {
                tab.start = Some(Start::Agent(start.clone()));
            }
        });
    }

    /// Marks the server's tabs of terminal `terminal`, whose program ended, as stopped.
    pub fn terminal_ended(&self, terminal: u64) {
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

    /// Marks the server's tabs of agent session `session`, which `by` ended, as stopped, so starting such a tab starts
    /// it anew instead of naming the ended session.
    pub fn session_ended(&self, session: u64, by: &Actor) {
        let shown = {
            let kept = self.kept.lock_repairing(KEPT_LOCK, |_| {});
            (kept.workspaces.iter().flat_map(|w| w.tabs.iter())).any(|tab| tab.kept() && tab.session == Some(session))
        };
        if !shown {
            return;
        }
        self.change_soon(|kept| {
            let tabs = kept.workspaces.iter_mut().flat_map(|w| w.tabs.iter_mut());
            for tab in tabs.filter(|tab| tab.kept() && tab.session == Some(session)) {
                tab.session = None;
                tab.stopped = true;
                tab.changed_by = Some(by.clone());
            }
        });
    }

    /// Puts the tab `by` opened without the server on the list of workspace `known.workspace`, or gives the one
    /// the server has of the same session, terminal or conversation; `start` starts it again after a restart.
    pub fn register(&self, known: KnownTab, start: Option<Start>, by: &Actor) -> Result<TabEntry, Refusal> {
        let kind = kind_of(&known.kind)
            .ok_or_else(|| Refusal::Refused("the server does not know this kind of tab".to_owned()))?;
        self.commit(|kept| {
            let workspace = (kept.workspaces.iter_mut())
                .find(|w| w.owned() && w.id == known.workspace)
                .ok_or(Refusal::Unknown)?;
            let keyed = |tab: &Tab| tab.kept() && known.opened_once.is_some() && tab.key == known.opened_once;
            let found = (workspace.tabs.iter().position(keyed))
                .or_else(|| workspace.tabs.iter().position(|tab| registered_as(tab, &known)));
            let at = match found {
                Some(at) => at,
                None => {
                    workspace.tabs.push(Tab::kept_new(kind, &known.title, None, None));
                    workspace.tabs.len() - 1
                }
            };
            let tab = workspace.tabs.get_mut(at).ok_or(Refusal::Unknown)?;
            take_known(tab, known, start);
            tab.opened_by.get_or_insert_with(|| by.clone());
            let tab = tab.clone();
            Ok(entry(workspace, &tab))
        })
    }
}

/// How long and how many keys of closed tabs' opens are remembered: longer than a client retries an open.
const CLOSED_FOR_SECS: u64 = 7 * 24 * 60 * 60;
const CLOSED_AT_MOST: usize = 1024;

/// Remembers that `by` closed the tab the open of `key` made, forgetting keys past their time or beyond the count.
fn remember_closed(kept: &mut Kept, key: String, by: Actor) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    kept.closed
        .retain(|_, closed| now.saturating_sub(closed.at) < CLOSED_FOR_SECS);
    while kept.closed.len() >= CLOSED_AT_MOST {
        let oldest = (kept.closed.iter())
            .min_by_key(|(_, closed)| closed.at)
            .map(|(key, _)| key.clone());
        let Some(oldest) = oldest else { break };
        kept.closed.remove(&oldest);
    }
    kept.closed.insert(key, Closed { at: now, by: Some(by) });
}

/// `None` for a kind of a newer client.
fn kind_of(kind: &TabKind) -> Option<Kind> {
    match kind {
        TabKind::Agent => Some(Kind::Agent),
        TabKind::Terminal => Some(Kind::Terminal),
        TabKind::Unknown(_) => None,
    }
}

/// Whether `tab` is the one `known` registers: the same running terminal, session or conversation.
fn registered_as(tab: &Tab, known: &KnownTab) -> bool {
    if Some(tab.kind) != kind_of(&known.kind) {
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
        tab.id = new_id();
    }
    if tab.agent.is_none() {
        tab.agent = known.agent;
    }
    if tab.start.is_none() {
        tab.start = start;
    }
    if tab.key.is_none() {
        tab.key = known.opened_once;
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
