//! What the fuzz targets of the agent connections check of the thread they fill.
#![expect(clippy::panic, reason = "fuzz harness: a failure is the finding")]

use std::collections::{HashMap, HashSet};

use crate::model::{EntryId, Lane};
use crate::thread::{Held, Thread};
use crate::update::{Change, Update};

mod copies;

pub use copies::copies;

/// A thread with the timelines a list rebuilds from the changes alone, as the UI's virtualised list does.
pub struct Replay {
    pub(crate) thread: Thread,
    /// The thread as a client in another process keeps it, which takes a patch per update.
    copy: Thread,
    /// A copy that takes what its texts gained as additions (E462), a patch per update.
    growing: Follower,
    /// One that takes a patch for every [`BEHIND`] updates, whose changes coalesced meanwhile.
    behind: Follower,
    lanes: HashMap<Lane, Vec<EntryId>>,
    removed: HashSet<EntryId>,
}

/// How many updates the copy that falls behind takes at once.
const BEHIND: usize = 3;

/// A copy with what its server keeps of it.
struct Follower {
    copy: Thread,
    held: Held,
    waiting: HashSet<Change>,
    updates: usize,
}

impl Follower {
    fn new(thread: &Thread) -> Follower {
        Follower {
            copy: thread.clone(),
            held: Held::whole(thread),
            waiting: HashSet::new(),
            updates: 0,
        }
    }

    /// Notes `changes` of `thread` and takes what waits once `every` updates came; whether it did.
    fn follow(&mut self, thread: &Thread, changes: &[Change], every: usize) -> bool {
        self.waiting.extend(changes.iter().cloned());
        self.updates += 1;
        if !self.updates.is_multiple_of(every) {
            return false;
        }
        let changes: Vec<Change> = self.waiting.drain().collect();
        match thread.patch_onto(&mut self.held, &changes) {
            Some(patch) => assert!(self.copy.apply_patch(patch), "the copy holds what its server thinks"),
            None => self.copy = thread.clone(),
        }
        true
    }
}

impl Replay {
    /// A replay of `thread`, which must be new.
    pub fn new(thread: Thread) -> Replay {
        Replay {
            copy: thread.clone(),
            growing: Follower::new(&thread),
            behind: Follower::new(&thread),
            thread,
            lanes: HashMap::new(),
            removed: HashSet::new(),
        }
    }

    /// The thread as the updates left it.
    pub fn thread(&self) -> &Thread {
        &self.thread
    }

    /// Applies `update`, then checks that the changes it reported rebuild every timeline, that the thread's lookups
    /// agree with its timelines, that no id comes back once removed, and that a copy laid out from patches keeps up.
    pub fn apply(&mut self, update: Update) {
        let next = self.thread.next;
        let changes = self.thread.apply(update);
        match self.thread.patch(&changes) {
            Some(patch) => assert!(self.copy.apply_patch(patch)),
            None => self.copy = self.thread.clone(),
        }
        self.growing.follow(&self.thread, &changes, 1);
        let caught_up = self.behind.follow(&self.thread, &changes, BEHIND);
        for change in changes {
            match change {
                Change::Inserted { lane, id, index } => {
                    assert!(id.0 >= next && !self.removed.contains(&id), "{id:?} again");
                    let list = self.lanes.entry(lane).or_default();
                    assert!(index <= list.len(), "{id:?} inserted at {index} of {}", list.len());
                    list.insert(index, id);
                }
                Change::Removed { lane, id } => {
                    let list = self.lanes.entry(lane).or_default();
                    let at = list.iter().position(|known| *known == id);
                    list.remove(at.unwrap_or_else(|| panic!("{id:?} removed but never inserted")));
                    self.removed.insert(id);
                }
                Change::Updated { lane, id } => {
                    assert!(
                        self.lanes.get(&lane).is_some_and(|list| list.contains(&id)),
                        "{id:?} updated"
                    );
                }
                Change::Cleared => {
                    self.removed.extend(self.lanes.values().flatten().copied());
                    self.lanes.clear();
                }
                Change::Header(_)
                | Change::Usage
                | Change::Todos
                | Change::Subagent(_)
                | Change::Background
                | Change::BackgroundOutput => {}
            }
        }
        self.check();
        assert_copy(&self.copy, &self.thread);
        assert_copy(&self.growing.copy, &self.thread);
        if caught_up {
            assert_copy(&self.behind.copy, &self.thread);
        }
    }

    fn check(&self) {
        let thread = &self.thread;
        let mut lanes: Vec<Lane> = vec![Lane::Main];
        lanes.extend(thread.lanes.keys().cloned().map(Lane::Subagent));
        lanes.extend(self.lanes.keys().cloned());
        let mut entries = 0;
        for lane in &lanes {
            let ids: Vec<EntryId> = thread.entries(lane).iter().map(|entry| entry.id).collect();
            let rebuilt = self.lanes.get(lane).map_or(&[][..], Vec::as_slice);
            assert_eq!(ids, rebuilt, "{lane:?}");
            for (index, id) in ids.iter().enumerate() {
                assert_eq!(thread.place(*id), Some((lane, index)), "{id:?}");
                assert!(id.0 < thread.next);
            }
        }
        for lane in thread.lanes.keys() {
            entries += thread.entries(&Lane::Subagent(lane.clone())).len();
        }
        entries += thread.main.len();
        assert_eq!(thread.places.len(), entries, "places of entries that are gone");
        for (key, id) in thread.keys.iter() {
            assert!(thread.entry(*id).is_some(), "{key} names {id:?}, which is gone");
        }
        let agents: HashSet<&str> = thread.subagents.iter().map(|agent| agent.key.as_str()).collect();
        let timelines: HashSet<&str> = thread.lanes.keys().map(String::as_str).collect();
        assert_eq!(agents.len(), thread.subagents.len(), "a subagent twice");
        assert_eq!(agents, timelines, "subagents and their timelines");
    }
}

/// Holds `copy` to `thread`: its timelines, lookups and background items.
fn assert_copy(copy: &Thread, thread: &Thread) {
    assert_eq!(copy.main, thread.main);
    for owner in thread.lanes.keys() {
        let lane = Lane::Subagent(owner.clone());
        assert_eq!(copy.entries(&lane), thread.entries(&lane), "{lane:?} of the copy");
    }
    assert_eq!(copy.places, thread.places, "places of the copy");
    assert_eq!(copy.keys, thread.keys, "keys of the copy");
    assert!(copy.next <= thread.next, "next id of the copy");
    assert_eq!(copy.background, thread.background, "background items of the copy");
}
