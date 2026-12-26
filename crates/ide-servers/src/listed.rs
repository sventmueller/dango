//! The workspaces of this Mac's server as the app knows them (docs/phase-25.md, E378–E388): the list the server gave
//! last with the changes it answered since, the ids of their rows, and what the server has yet to answer.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use ide_core::settings::{State, StateKey};
use ide_wire::{WorkspaceEntry, WorkspaceList};

const KEPT: StateKey<WorkspaceList> = StateKey::new("serverWorkspaces", WorkspaceList::default);

/// Row ids of listed workspaces without a window start here, far from the windows' ids, which count up from one, and
/// from the ids of the workspaces a launch has yet to put back, which count down from the top.
const FIRST_ROW: u64 = 1 << 48;

/// Finds where the links on the way to a folder lead, without holding up the main thread for a slow disk.
pub trait Resolve: Default {
    /// `folder` with its links resolved, as far as that is known.
    fn resolve(&self, folder: &Path) -> PathBuf;
}

/// What a list the server gave changed.
#[derive(Debug, PartialEq)]
pub struct Taken {
    /// It is the first since the server answers.
    pub first: bool,
    pub gone: Vec<WorkspaceEntry>,
    /// The server came back with an empty list, so it lost its state rather than had every workspace removed.
    pub lost: bool,
}

/// The list of this Mac's server as the app knows it, and what waits for the server's answers.
#[derive(Default)]
pub struct Lists<R> {
    known: RefCell<WorkspaceList>,
    /// Whether the server answers now; the list is the one it gave last otherwise.
    live: Cell<bool>,
    /// Whether the windows of the record before the server owned the list are on it.
    migrated: Cell<bool>,
    /// Whether they are being put on it now.
    migrating: Cell<bool>,
    first_read: Cell<bool>,
    /// The row ids of listed workspaces without a window, by their server id.
    rows: RefCell<HashMap<String, u64>>,
    next_row: Cell<u64>,
    /// The workspaces whose renaming the server has yet to answer, with the name the user gave since, which goes
    /// next; one at a time, so that names given in a row arrive in their order.
    renaming: RefCell<HashMap<String, Option<String>>>,
    /// The resolved folders being opened while the server makes them workspaces, which a closed window's removal and
    /// another client's list leave alone.
    opening: RefCell<HashSet<PathBuf>>,
    real: R,
}

impl<R: Resolve> Lists<R> {
    /// The workspaces in the server's order.
    pub fn entries(&self) -> Vec<WorkspaceEntry> {
        self.known.borrow().workspaces.clone()
    }

    pub fn revision(&self) -> u64 {
        self.known.borrow().revision
    }

    /// Whether the server answers, so the list may change.
    pub fn is_live(&self) -> bool {
        self.live.get()
    }

    /// `folder` as the server compares folders, with its links resolved where it exists.
    pub fn resolved(&self, folder: &Path) -> PathBuf {
        self.real.resolve(folder)
    }

    pub fn entry_of(&self, folder: &Path) -> Option<WorkspaceEntry> {
        let folder = self.resolved(folder);
        (self.known.borrow().workspaces.iter())
            .find(|entry| self.resolved(&entry.folder) == folder)
            .cloned()
    }

    /// Whether `folder` is being opened while the server makes it a workspace.
    pub fn is_opening(&self, folder: &Path) -> bool {
        self.opening.borrow().contains(&self.resolved(folder))
    }

    pub fn entry(&self, id: &str) -> Option<WorkspaceEntry> {
        (self.known.borrow().workspaces.iter())
            .find(|entry| entry.id == id)
            .cloned()
    }

    /// The row id of listed workspace `id`, which stays the same while the app runs.
    pub fn row_id(&self, id: &str) -> u64 {
        let mut rows = self.rows.borrow_mut();
        if let Some(row) = rows.get(id) {
            return *row;
        }
        let row = FIRST_ROW + self.next_row.get();
        self.next_row.set(self.next_row.get() + 1);
        rows.insert(id.to_owned(), row);
        row
    }

    pub fn of_row(&self, row: u64) -> Option<WorkspaceEntry> {
        self.entry(&self.row_key(row)?)
    }

    /// What row id `row` was given for: a listed workspace's id, or an added server's key and its workspace's id on
    /// two lines.
    pub fn row_key(&self, row: u64) -> Option<String> {
        (self.rows.borrow().iter())
            .find(|(_, known)| **known == row)
            .map(|(id, _)| id.clone())
    }

    /// Takes `entry` in at once, as the server answered a change, before its list says so.
    pub fn note(&self, entry: WorkspaceEntry) {
        let mut known = self.known.borrow_mut();
        match known.workspaces.iter_mut().find(|known| known.id == entry.id) {
            Some(known) => *known = entry,
            None => known.workspaces.push(entry),
        }
    }

    pub fn forget(&self, id: &str) {
        self.known.borrow_mut().workspaces.retain(|entry| entry.id != id);
    }

    /// Takes `list` in and gives the ids it no longer holds.
    fn replace(&self, list: WorkspaceList) -> Vec<WorkspaceEntry> {
        let old = std::mem::replace(&mut *self.known.borrow_mut(), list);
        let known = self.known.borrow();
        (old.workspaces.into_iter())
            .filter(|entry| !known.workspaces.iter().any(|now| now.id == entry.id))
            .collect()
    }

    /// Reads the list the server gave last, for the launch before the server answers; `migrated` says whether the
    /// windows of the record before the server owned the list are on it.
    pub fn load(&self, migrated: bool) {
        *self.known.borrow_mut() = State::load_user().get(&KEPT);
        self.migrated.set(migrated);
    }

    /// Keeps the list as it is now for the next launch.
    pub fn store(&self) -> std::io::Result<()> {
        State::load_user().set(&KEPT, &*self.known.borrow())
    }

    /// The server answers, and `keeps` a list to change; the next one it gives is the first.
    pub fn connected(&self, keeps: bool) {
        self.live.set(keeps);
        self.first_read.set(true);
    }

    /// The server went away: the list stays as it was, without changes until it is back.
    pub fn disconnected(&self) {
        self.live.set(false);
    }

    /// The server gave `list`, which takes the place of the one before unless a newer one overtook it.
    pub fn take(&self, mut list: WorkspaceList) -> Taken {
        let first = self.first_read.replace(false);
        if !first && list.revision < self.revision() {
            return Taken {
                first,
                gone: Vec::new(),
                lost: false,
            };
        }
        if !first && list.revision == self.revision() {
            // What the list lacks at the revision known already was noted since it was read.
            let noted: Vec<WorkspaceEntry> = (self.entries().into_iter())
                .filter(|entry| !list.workspaces.iter().any(|listed| listed.id == entry.id))
                .collect();
            list.workspaces.extend(noted);
        }
        let gone = self.replace(list);
        let lost = first && !gone.is_empty() && self.known.borrow().workspaces.is_empty();
        Taken { first, gone, lost }
    }

    /// Whether the windows of the record before the server owned the list are on it.
    pub fn is_migrated(&self) -> bool {
        self.migrated.get()
    }

    /// Starts putting them on it; false while that runs already.
    pub fn start_migrating(&self) -> bool {
        !self.migrating.replace(true)
    }

    /// That ended, with `all` of them on the list or not.
    pub fn stop_migrating(&self, all: bool) {
        self.migrating.set(false);
        if all {
            self.migrated.set(true);
        }
    }

    /// Whether a launch leaves out the window of `folder` from the last run: the server no longer lists it, as another
    /// client removed it while the app was not running; before the record went onto the server, or without a list read
    /// once, every window comes back.
    pub fn leaves_out(&self, folder: &Path) -> bool {
        self.is_migrated() && self.revision() > 0 && self.entry_of(folder).is_none()
    }

    pub fn others(&self, shown: impl IntoIterator<Item = PathBuf>) -> Vec<WorkspaceEntry> {
        let shown: HashSet<PathBuf> = shown.into_iter().map(|folder| self.resolved(&folder)).collect();
        (self.entries().into_iter())
            .filter(|entry| !shown.contains(&self.resolved(&entry.folder)))
            .collect()
    }

    /// `folder`, resolved, is being opened while the server makes it a workspace.
    pub fn open(&self, folder: PathBuf) {
        self.opening.borrow_mut().insert(folder);
    }

    /// The server made `folder`, resolved, a workspace or did not.
    pub fn opened(&self, folder: &Path) {
        self.opening.borrow_mut().remove(folder);
    }

    /// The user named workspace `id` `name`; whether the name goes to the server now, else after the one it has yet to
    /// answer.
    pub fn rename(&self, id: &str, name: &str) -> bool {
        if let Some(mut entry) = self.entry(id) {
            name.clone_into(&mut entry.name);
            self.note(entry);
        }
        let mut renaming = self.renaming.borrow_mut();
        if let Some(next) = renaming.get_mut(id) {
            *next = Some(name.to_owned());
            return false;
        }
        renaming.insert(id.to_owned(), None);
        true
    }

    /// The server answered the name of workspace `id`; the one the user gave since, which goes to it now.
    pub fn renamed(&self, id: &str) -> Option<String> {
        let mut renaming = self.renaming.borrow_mut();
        let next = renaming.remove(id).flatten()?;
        renaming.insert(id.to_owned(), None);
        Some(next)
    }
}

/// The place `to` that `Call::MoveWorkspace` takes to put `id` right before `before`, else right after `after`,
/// among `ids` without it; `None` when `id` is not among them.
pub fn place(ids: &[String], id: &str, after: Option<&str>, before: Option<&str>) -> Option<usize> {
    if !ids.iter().any(|known| known == id) {
        return None;
    }
    let others: Vec<&String> = ids.iter().filter(|known| *known != id).collect();
    let at = |wanted: &str| others.iter().position(|known| *known == wanted);
    Some(match (before.and_then(at), after.and_then(at)) {
        (Some(before), _) => before,
        (None, Some(after)) => after + 1,
        (None, None) => others.len(),
    })
}

#[cfg(test)]
mod tests;
