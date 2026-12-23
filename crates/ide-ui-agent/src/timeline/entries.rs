//! Which entries of the thread have a row, in which order, and what a new state of the thread changes about them.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ide_thread::{Change, Entry, EntryId, EntryKind, Lane, Thread};

use crate::cards::hooks::{is_hidden_hook, is_quiet_hook, is_running_hook};

/// The thread a timeline shows and its rows: the entries of the main lane it does not hide.
pub(super) struct Entries {
    thread: Arc<Thread>,
    rows: Vec<Arc<Entry>>,
    positions: HashMap<EntryId, usize>,
    /// Only the conversation shows: no tools, thinking or status lines.
    focus: bool,
}

/// What a new state of the thread did to the rows.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Taken {
    /// Rows came or went.
    pub(super) structural: bool,
    /// The rows from before are still the first ones, in the same order.
    pub(super) appended: bool,
    /// The entries that lost their row.
    pub(super) gone: Vec<EntryId>,
    /// The rows whose entries changed.
    pub(super) changed: HashSet<usize>,
    /// The rows of subagents' cards whose subagents did something.
    pub(super) owners: HashSet<usize>,
}

impl Entries {
    pub(super) fn new(thread: Arc<Thread>) -> Entries {
        let rows = shown(&thread, false);
        Entries {
            positions: positions(&rows),
            thread,
            rows,
            focus: false,
        }
    }

    pub(super) fn thread(&self) -> &Arc<Thread> {
        &self.thread
    }

    pub(super) fn rows(&self) -> &[Arc<Entry>] {
        &self.rows
    }

    pub(super) fn at(&self, row: usize) -> Option<&Arc<Entry>> {
        self.rows.get(row)
    }

    pub(super) fn row_of(&self, id: EntryId) -> Option<usize> {
        self.positions.get(&id).copied()
    }

    /// The row of the entry the cards' buttons know as `id`.
    pub(super) fn row_of_number(&self, id: u64) -> Option<usize> {
        self.positions
            .iter()
            .find_map(|(entry, row)| (entry.get() == id).then_some(*row))
    }

    /// The row whose card shows the subagent or tool call `key`.
    pub(super) fn owner_row(&self, key: &str) -> Option<usize> {
        let mut key = key.to_string();
        for _ in 0..8 {
            let entry = self.thread.entry_by_key(&key)?;
            if let Some(row) = self.row_of(entry.id) {
                return Some(row);
            }
            match self.thread.place(entry.id) {
                Some((Lane::Subagent(parent), _)) => key = parent.clone(),
                _ => return None,
            }
        }
        None
    }

    pub(super) fn focus(&self) -> bool {
        self.focus
    }

    /// Shows only the conversation, or everything again; the entries that lost their row.
    pub(super) fn set_focus(&mut self, on: bool) -> Vec<EntryId> {
        self.focus = on;
        let thread = self.thread.clone();
        self.reindex(&thread).1
    }

    /// Takes in `thread`, which `changes` led to; changes of content only keep the rows as they are.
    pub(super) fn take(&mut self, thread: Arc<Thread>, changes: &[Change]) -> Taken {
        let structural = self.structure_changed(&thread, changes);
        let (appended, gone) = if !structural || self.append(&thread, changes) {
            (true, Vec::new())
        } else {
            self.reindex(&thread)
        };
        self.thread = thread;
        let (changed, owners) = self.touched(changes);
        Taken {
            structural,
            appended,
            gone,
            changed,
            owners,
        }
    }

    /// The memory the index of the rows takes beside the entries.
    pub(super) fn layout_bytes(&self) -> usize {
        self.positions.capacity() * size_of::<(EntryId, usize)>() + self.rows.capacity() * size_of::<Arc<Entry>>()
    }

    fn structure_changed(&self, thread: &Thread, changes: &[Change]) -> bool {
        if self.thread.entries(&Lane::Main).len() != thread.entries(&Lane::Main).len() {
            return true;
        }
        changes.iter().any(|change| match change {
            Change::Cleared | Change::Inserted { lane: Lane::Main, .. } | Change::Removed { lane: Lane::Main, .. } => {
                true
            }
            Change::Updated { lane: Lane::Main, id } => self.reshapes(thread, *id),
            _ => false,
        })
    }

    /// Whether the change of the entry `id` in `thread` adds or removes rows: it shows or hides it, or it is gone.
    fn reshapes(&self, thread: &Thread, id: EntryId) -> bool {
        match (self.thread.entry(id), thread.entry(id)) {
            (Some(old), Some(new)) => {
                is_quiet_hook(old) != is_quiet_hook(new)
                    || is_running_hook(old) != is_running_hook(new)
                    || matches!(old.kind, EntryKind::UserMessage(_)) != matches!(new.kind, EntryKind::UserMessage(_))
                    || (self.focus && hidden_in_focus(old) != hidden_in_focus(new))
            }
            _ => true,
        }
    }

    /// Adds entries at the end without building the index of the earlier rows again; whether that was all `changes`
    /// did. An earlier entry may change with them, as a thread cuts the output of its older tool calls, as long as
    /// that shows or hides no row.
    fn append(&mut self, thread: &Thread, changes: &[Change]) -> bool {
        let previous = self.thread.entries(&Lane::Main).len();
        let entries = thread.entries(&Lane::Main);
        let Some(tail) = entries.get(previous..).filter(|tail| !tail.is_empty()) else {
            return false;
        };
        let mut next = previous;
        for change in changes {
            match change {
                Change::Cleared | Change::Removed { lane: Lane::Main, .. } => return false,
                Change::Inserted {
                    lane: Lane::Main,
                    id,
                    index,
                } => {
                    if *index != next || entries.get(next).is_none_or(|entry| entry.id != *id) {
                        return false;
                    }
                    next += 1;
                }
                Change::Updated { lane: Lane::Main, id }
                    if thread
                        .place(*id)
                        .is_none_or(|(_, index)| index < previous && self.reshapes(thread, *id)) =>
                {
                    return false;
                }
                _ => {}
            }
        }
        if next != entries.len() || tail.iter().any(|entry| is_quiet_hook(entry) || is_running_hook(entry)) {
            return false;
        }
        for entry in tail.iter().filter(|entry| !self.focus || !hidden_in_focus(entry)) {
            self.positions.insert(entry.id, self.rows.len());
            self.rows.push(entry.clone());
        }
        true
    }

    /// Builds the rows anew, in linear time; whether those from before are still the first ones, and which entries
    /// lost theirs.
    fn reindex(&mut self, thread: &Thread) -> (bool, Vec<EntryId>) {
        let rows = shown(thread, self.focus);
        let positions = positions(&rows);
        let appended = rows.len() >= self.rows.len() && self.rows.iter().zip(&rows).all(|(old, new)| old.id == new.id);
        let gone = (self.rows.iter().map(|entry| entry.id))
            .filter(|id| !positions.contains_key(id))
            .collect();
        self.rows = rows;
        self.positions = positions;
        (appended, gone)
    }

    /// The rows whose entries `changes` changed, which take their new state, and those of subagents' cards whose
    /// subagents did something.
    fn touched(&mut self, changes: &[Change]) -> (HashSet<usize>, HashSet<usize>) {
        let mut changed = HashSet::new();
        let mut owners = HashSet::new();
        for change in changes {
            match change {
                Change::Updated { lane: Lane::Main, id } => {
                    if let Some(row) = self.row_of(*id) {
                        if let Some((_, index)) = self.thread.place(*id) {
                            self.rows[row] = self.thread.entries(&Lane::Main)[index].clone();
                        }
                        changed.insert(row);
                    }
                }
                Change::Updated {
                    lane: Lane::Subagent(key),
                    ..
                }
                | Change::Inserted {
                    lane: Lane::Subagent(key),
                    ..
                }
                | Change::Removed {
                    lane: Lane::Subagent(key),
                    ..
                }
                | Change::Subagent(key) => owners.extend(self.owner_row(key)),
                _ => {}
            }
        }
        (changed, owners)
    }
}

fn positions(rows: &[Arc<Entry>]) -> HashMap<EntryId, usize> {
    rows.iter().enumerate().map(|(row, entry)| (entry.id, row)).collect()
}

/// Whether the focus view leaves `entry` out: tools, thinking, to-dos, settled requests and status lines but errors.
fn hidden_in_focus(entry: &Entry) -> bool {
    match &entry.kind {
        EntryKind::UserMessage(_) | EntryKind::AgentMessage(_) => false,
        EntryKind::PermissionRequest(r) => r.state != ide_thread::RequestState::Pending,
        EntryKind::Question(_) | EntryKind::PlanApproval(_) => false,
        EntryKind::Notice(ide_thread::Notice::Error { .. }) => false,
        EntryKind::Notice(ide_thread::Notice::Info { level, .. }) => *level != ide_thread::InfoLevel::Warning,
        EntryKind::ToolCall(_)
        | EntryKind::Thought(_)
        | EntryKind::Todos(_)
        | EntryKind::Notice(_)
        | EntryKind::Unknown(_) => true,
    }
}

/// The entries of the main lane that get a row: no hook that ran fine or still runs, and in the focus view nothing that
/// is not conversation.
fn shown(thread: &Thread, focus: bool) -> Vec<Arc<Entry>> {
    thread
        .entries(&Lane::Main)
        .iter()
        .filter(|entry| !is_hidden_hook(entry) && !(focus && hidden_in_focus(entry)))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests;
