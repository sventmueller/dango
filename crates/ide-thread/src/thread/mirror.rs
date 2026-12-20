//! A thread's copy in another process (E291): what a batch of changes touched, carried as data and laid onto the
//! copy, so a streamed word does not send the whole thread across the server's socket.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use ide_core::json::{As, List, Readable, named_fields};
use ide_core::unknown::readable_value;
use serde::{Deserialize, Serialize};

use super::Thread;
use super::growth::{Growth, Tail};
use crate::model::{
    Activity, BackgroundItem, Entry, EntryId, Lane, RateLimit, Status, Subagent, ThreadId, Todo, Usage,
};
use crate::update::Change;

named_fields! {
    /// What the thread used and the limits it runs under.
    Consumption { usage: Arc<Usage>, rate_limits: Arc<Vec<RateLimit>> }
}

named_fields! {
    /// A timeline with the entries in it.
    Timeline { lane: Lane, entries: Vec<EntryId> }
}

/// What changes touched of a thread, as it is now.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadPatch {
    head: Head,
    /// A copy that cannot read one of these keeps what it has.
    #[serde(default, with = "As::<Readable<Consumption>>")]
    usage: Option<(Arc<Usage>, Arc<Vec<RateLimit>>)>,
    #[serde(default, deserialize_with = "readable_value")]
    todos: Option<Arc<Vec<Todo>>>,
    subagents: Option<Arc<Vec<Subagent>>>,
    pub(super) background: Option<Arc<Vec<BackgroundItem>>>,
    /// The timelines entries joined or left, with the ids of their entries in order.
    #[serde(default, with = "As::<List<Timeline>>")]
    order: Vec<(Lane, Vec<EntryId>)>,
    /// The entries that joined or changed.
    #[serde(default)]
    pub(super) entries: Vec<Entry>,
    /// What texts of other entries gained, for a copy that holds their start (E462).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) grown: Vec<Growth>,
    /// What the outputs of background items gained, likewise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) tails: Vec<Tail>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Head {
    id: ThreadId,
    title: String,
    agent: String,
    #[serde(rename = "folder")]
    cwd: PathBuf,
    #[serde(rename = "conversation")]
    session: Option<String>,
    #[serde(deserialize_with = "super::busy_unless_known")]
    status: Status,
    #[serde(default, deserialize_with = "readable_value")]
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
            grown: Vec::new(),
            tails: Vec::new(),
        };
        let mut reordered = HashSet::new();
        let mut touched = HashSet::new();
        for change in changes {
            match change {
                Change::Cleared => return None,
                Change::Header(_) => {}
                Change::Usage => patch.usage = Some((self.usage.clone(), self.rate_limits.clone())),
                Change::Todos => patch.todos = Some(self.todos.clone()),
                Change::Subagent(_) => patch.subagents = Some(self.subagents.clone()),
                Change::Background | Change::BackgroundOutput => {
                    patch.background = Some(self.background.clone());
                }
                Change::Inserted { lane, id, .. } => {
                    reordered.insert(lane.clone());
                    touched.insert(*id);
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
        Some(patch)
    }

    /// Lays `patch` onto this copy, which knew the thread as of the patch's subscriber's previous batch or later;
    /// false, and nothing laid, where the copy does not hold the start of a text the patch adds to.
    #[must_use]
    pub fn apply_patch(&mut self, patch: ThreadPatch) -> bool {
        if !self.goes_on_in(&patch) {
            return false;
        }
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
        if let Some(background) = patch.background {
            self.running = super::running(&background);
            self.background = background;
        }
        let keys: Vec<(String, EntryId)> = (patch.entries.iter())
            .filter_map(|entry| Some((entry.key.clone()?, entry.id)))
            .collect();
        let mut fresh: HashMap<EntryId, Arc<Entry>> = patch
            .entries
            .into_iter()
            .map(|entry| (entry.id, Arc::new(entry)))
            .collect();
        let mut left = HashSet::new();
        for (lane, ids) in patch.order {
            self.reorder(&lane, &ids, &mut fresh, &mut left);
        }
        for (id, entry) in fresh {
            if let Some(slot) = self.slot_mut(id) {
                *slot = entry;
            }
        }
        self.grow(patch.grown, patch.tails);
        let places = &self.places;
        left.retain(|id| !places.contains_key(id));
        if !left.is_empty() {
            Arc::make_mut(&mut self.keys).retain(|_, id| !left.contains(id));
        }
        let keys: Vec<_> = (keys.into_iter())
            .filter(|(key, id)| places.contains_key(id) && self.keys.get(key) != Some(id))
            .collect();
        if !keys.is_empty() {
            Arc::make_mut(&mut self.keys).extend(keys);
        }
        true
    }

    /// Where the entry with `id` lies.
    pub(super) fn slot_mut(&mut self, id: EntryId) -> Option<&mut Arc<Entry>> {
        let (lane, index) = self.places.get(&id)?;
        let timeline = match lane {
            Lane::Main => &mut self.main,
            Lane::Subagent(owner) => self.lanes.get_mut(owner)?,
        };
        timeline.get_mut(*index)
    }

    /// Puts the entries `ids` of `lane` in that order, each from `fresh` or as the lane has it, and keeps `places` and
    /// `next` right for it from the first entry that moved on; entries that went join `left`.
    fn reorder(
        &mut self,
        lane: &Lane,
        ids: &[EntryId],
        fresh: &mut HashMap<EntryId, Arc<Entry>>,
        left: &mut HashSet<EntryId>,
    ) {
        let timeline = match lane {
            Lane::Main => &mut self.main,
            Lane::Subagent(owner) => self.lanes.entry(owner.clone()).or_default(),
        };
        let kept = timeline
            .iter()
            .zip(ids)
            .take_while(|(entry, id)| entry.id == **id)
            .count();
        if kept == timeline.len() && kept == ids.len() {
            return;
        }
        let known: HashMap<EntryId, Arc<Entry>> = timeline.drain(kept..).map(|entry| (entry.id, entry)).collect();
        let places = Arc::make_mut(&mut self.places);
        for id in known.keys() {
            if places.get(id).is_some_and(|(at, _)| at == lane) {
                places.remove(id);
                left.insert(*id);
            }
        }
        for id in &ids[kept..] {
            let Some(entry) = fresh.remove(id).or_else(|| known.get(id).cloned()) else {
                continue;
            };
            places.insert(*id, (lane.clone(), timeline.len()));
            self.next = self.next.max(id.0 + 1);
            timeline.push(entry);
        }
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

#[cfg(test)]
mod tests;
