//! A thread's copy in another process (E291): what a batch of changes touched, carried as data and laid onto the
//! copy, so a streamed word does not send the whole thread across the server's socket.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::Thread;
use crate::model::{
    Activity, BackgroundItem, Entry, EntryId, Lane, RateLimit, Status, Subagent, ThreadId, Todo, Usage,
};
use crate::update::Change;

/// What changes touched of a thread, as it is now.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadPatch {
    head: Head,
    usage: Option<(Usage, Vec<RateLimit>)>,
    todos: Option<Vec<Todo>>,
    subagents: Option<Vec<Subagent>>,
    background: Option<(Vec<BackgroundItem>, usize)>,
    /// The timelines entries joined or left, with the ids of their entries in order.
    order: Vec<(Lane, Vec<EntryId>)>,
    /// The entries that joined or changed.
    entries: Vec<Entry>,
    /// The agent's keys of the entries that joined.
    keys: Vec<(String, EntryId)>,
    next: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Head {
    id: ThreadId,
    title: String,
    agent: String,
    cwd: PathBuf,
    session: Option<String>,
    status: Status,
    activity: Option<Activity>,
    mode: Option<String>,
    model: Option<String>,
    effort: Option<String>,
}

impl Thread {
    /// What `changes` touched, to lay onto a copy that knew the thread before them; none after a clearing, which
    /// takes the whole thread.
    pub fn patch(&self, changes: &[Change]) -> Option<ThreadPatch> {
        let mut patch = ThreadPatch {
            head: self.head(),
            usage: None,
            todos: None,
            subagents: None,
            background: None,
            order: Vec::new(),
            entries: Vec::new(),
            keys: Vec::new(),
            next: self.next,
        };
        let mut reordered = HashSet::new();
        let mut touched = HashSet::new();
        let mut joined = HashSet::new();
        for change in changes {
            match change {
                Change::Cleared => return None,
                Change::Header(_) => {}
                Change::Usage => patch.usage = Some((self.usage.clone(), self.rate_limits.clone())),
                Change::Todos => patch.todos = Some(self.todos.clone()),
                Change::Subagent(_) => patch.subagents = Some(self.subagents.clone()),
                Change::Background | Change::BackgroundOutput => {
                    patch.background = Some((self.background.clone(), self.running));
                }
                Change::Inserted { lane, id, .. } => {
                    reordered.insert(lane.clone());
                    touched.insert(*id);
                    joined.insert(*id);
                }
                Change::Removed { lane, .. } => {
                    reordered.insert(lane.clone());
                }
                Change::Updated { id, .. } => {
                    touched.insert(*id);
                }
            }
        }
        patch.order = (reordered.into_iter())
            .map(|lane| {
                let ids = self.entries(&lane).iter().map(|entry| entry.id).collect();
                (lane, ids)
            })
            .collect();
        patch.entries = touched.iter().filter_map(|id| self.entry(*id).cloned()).collect();
        patch.keys = (self.keys.iter())
            .filter(|(_, id)| joined.contains(id))
            .map(|(key, id)| (key.clone(), *id))
            .collect();
        Some(patch)
    }

    /// Lays `patch` onto this copy, which knew the thread as of the patch's subscriber's previous batch or later.
    pub fn apply_patch(&mut self, patch: ThreadPatch) {
        self.set_head(patch.head);
        if let Some((usage, limits)) = patch.usage {
            self.usage = usage;
            self.rate_limits = limits;
        }
        if let Some(todos) = patch.todos {
            self.todos = todos;
        }
        if let Some(subagents) = patch.subagents {
            self.subagents = subagents;
        }
        if let Some((background, running)) = patch.background {
            self.background = background;
            self.running = running;
        }
        let mut fresh: HashMap<EntryId, Arc<Entry>> = patch
            .entries
            .into_iter()
            .map(|entry| (entry.id, Arc::new(entry)))
            .collect();
        for (lane, ids) in patch.order {
            let known: HashMap<EntryId, Arc<Entry>> = self
                .entries(&lane)
                .iter()
                .map(|entry| (entry.id, Arc::clone(entry)))
                .collect();
            let entries = (ids.into_iter())
                .filter_map(|id| fresh.remove(&id).or_else(|| known.get(&id).cloned()))
                .collect();
            match lane {
                Lane::Main => self.main = entries,
                Lane::Subagent(owner) => {
                    self.lanes.insert(owner, entries);
                }
            }
        }
        for (id, entry) in fresh {
            let Some((lane, index)) = self.places.get(&id).cloned() else {
                continue;
            };
            let timeline = match &lane {
                Lane::Main => Some(&mut self.main),
                Lane::Subagent(owner) => self.lanes.get_mut(owner),
            };
            if let Some(slot) = timeline.and_then(|timeline| timeline.get_mut(index)) {
                *slot = entry;
            }
        }
        Arc::make_mut(&mut self.keys).extend(patch.keys);
        self.next = self.next.max(patch.next);
        self.repair();
    }

    fn head(&self) -> Head {
        Head {
            id: self.id.clone(),
            title: self.title.clone(),
            agent: self.agent.clone(),
            cwd: self.cwd.clone(),
            session: self.session.clone(),
            status: self.status,
            activity: self.activity,
            mode: self.mode.clone(),
            model: self.model.clone(),
            effort: self.effort.clone(),
        }
    }

    fn set_head(&mut self, head: Head) {
        self.id = head.id;
        self.title = head.title;
        self.agent = head.agent;
        self.cwd = head.cwd;
        self.session = head.session;
        self.status = head.status;
        self.activity = head.activity;
        self.mode = head.mode;
        self.model = head.model;
        self.effort = head.effort;
    }
}
