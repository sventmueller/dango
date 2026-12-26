//! Open objects by an id of their own (E97), which answers from worker threads carry instead of the object.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, Message};

use crate::back::Back;
use crate::workspace_host::Workspace;

/// Numbers that are never handed out twice, from 1 on.
#[derive(Debug, Default)]
pub struct Serial(Cell<u64>);

impl Serial {
    pub fn next(&self) -> u64 {
        self.0.set(self.0.get() + 1);
        self.0.get()
    }
}

pub struct Registry<T> {
    next: Cell<u64>,
    entries: RefCell<Vec<(u64, T)>>,
}

impl<T> Default for Registry<T> {
    fn default() -> Self {
        Registry {
            next: Cell::new(1),
            entries: RefCell::new(Vec::new()),
        }
    }
}

impl<T: Clone> Registry<T> {
    /// The id the next object gets, which no object had before.
    pub fn next_id(&self) -> u64 {
        let id = self.next.get();
        self.next.set(id + 1);
        id
    }

    /// Keeps `object` under `id`, which [`Registry::next_id`] handed out.
    pub fn insert(&self, id: u64, object: T) {
        self.entries.borrow_mut().push((id, object));
    }

    pub fn remove(&self, id: u64) -> Option<T> {
        let mut entries = self.entries.borrow_mut();
        let index = entries.iter().position(|(other, _)| *other == id)?;
        Some(entries.remove(index).1)
    }

    /// The object with `id`, unless it closed in the meantime.
    pub fn get(&self, id: u64) -> Option<T> {
        self.entries
            .borrow()
            .iter()
            .find(|(other, _)| *other == id)
            .map(|(_, object)| object.clone())
    }

    /// The open objects in the order they opened.
    pub fn all(&self) -> Vec<T> {
        self.entries.borrow().iter().map(|(_, object)| object.clone()).collect()
    }

    pub fn find(&self, mut f: impl FnMut(&T) -> bool) -> Option<T> {
        self.entries
            .borrow()
            .iter()
            .find(|(_, object)| f(object))
            .map(|(_, object)| object.clone())
    }

    pub fn retain(&self, mut f: impl FnMut(&T) -> bool) {
        self.entries.borrow_mut().retain(|(_, object)| f(object));
    }
}

/// A panel or tab that belongs to one workspace and shows its base path.
pub trait WorkspacePart {
    /// The workspace, unless it closed.
    fn workspace(&self) -> Option<Workspace>;
    /// The base path of the workspace.
    fn root(&self) -> &Path;
}

impl<T: WorkspacePart + Message> Registry<Retained<T>> {
    /// Runs `f` with the part `id`, if its workspace is still open.
    pub fn with(&self, id: u64, f: impl FnOnce(&T)) {
        if let Some(part) = self.get(id) {
            f(&part);
        }
    }

    /// The parts of open workspaces; those of closed workspaces are let go.
    pub fn live(&self) -> Vec<Retained<T>> {
        self.retain(|part| part.workspace().is_some());
        self.all()
    }

    /// The parts of workspaces whose base path is `root`, by the path the part keeps, whose links are resolved, or by
    /// one the workspace knows it by, as it was opened.
    pub fn for_root(&self, root: &Path) -> Vec<Retained<T>> {
        let opened_as = |workspace: Workspace| {
            [workspace.project_root(), workspace.project()]
                .iter()
                .flatten()
                .any(|path| path == root)
        };
        self.live()
            .into_iter()
            .filter(|part| part.root() == root || part.workspace().is_some_and(opened_as))
            .collect()
    }

    pub fn of(&self, workspace: Workspace) -> Option<Retained<T>> {
        self.find(|part| part.workspace() == Some(workspace))
    }

    /// Lets go of the parts of `workspace` and of closed workspaces.
    pub fn detach(&self, workspace: Workspace) {
        self.retain(|part| part.workspace().is_some_and(|w| w != workspace));
    }
}

impl<T: Message> Registry<Weak<T>> {
    /// The object `id`, unless it was closed and let go.
    pub fn load(&self, id: u64) -> Option<Retained<T>> {
        self.get(id)?.load()
    }

    /// Runs `f` with the object `id`, if it is still open.
    pub fn with(&self, id: u64, f: impl FnOnce(&T)) {
        if let Some(object) = self.load(id) {
            f(&object);
        }
    }

    /// The objects still open; the ids of the others are let go.
    pub fn live(&self) -> Vec<Retained<T>> {
        self.retain(|object| object.load().is_some());
        self.entries
            .borrow()
            .iter()
            .filter_map(|(_, object)| object.load())
            .collect()
    }
}

/// The way back to the object `id` of a registry from another thread or a later answer; it finds nothing once the object
/// closed.
pub struct Handle<T: 'static> {
    registry: Back<Registry<T>>,
    id: u64,
}

impl<T: 'static> Clone for Handle<T> {
    fn clone(&self) -> Handle<T> {
        Handle {
            registry: self.registry.clone(),
            id: self.id,
        }
    }
}

impl<T: 'static> Handle<T> {
    pub fn new(registry: &Rc<Registry<T>>, id: u64, mtm: MainThreadMarker) -> Handle<T> {
        Handle {
            registry: Back::new(registry, mtm),
            id,
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }
}

impl<T: Message> Handle<Retained<T>> {
    /// The object while it is open, on the main thread.
    #[track_caller]
    pub fn get(&self) -> Option<Retained<T>> {
        self.registry.with(|open| open.get(self.id))?
    }

    /// Runs `f` with the object, if it is still open.
    #[track_caller]
    pub fn with(&self, f: impl FnOnce(&T)) {
        if let Some(object) = self.get() {
            f(&object);
        }
    }
}

impl<T: Message> Handle<Weak<T>> {
    /// The object while it is open, on the main thread.
    #[track_caller]
    pub fn get(&self) -> Option<Retained<T>> {
        self.registry.with(|open| open.load(self.id))?
    }

    /// Runs `f` with the object, if it is still open.
    #[track_caller]
    pub fn with(&self, f: impl FnOnce(&T)) {
        if let Some(object) = self.get() {
            f(&object);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_start_at_one_and_are_not_given_twice() {
        let serial = Serial::default();
        assert_eq!([serial.next(), serial.next(), serial.next()], [1, 2, 3]);
    }

    #[test]
    fn an_answer_for_an_object_that_closed_finds_nothing() {
        let open: Registry<Rc<&str>> = Registry::default();
        let first = open.next_id();
        open.insert(first, Rc::new("first"));
        let second = open.next_id();
        open.insert(second, Rc::new("second"));
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || tx.send((first, "answer")).unwrap());
        open.remove(first);
        worker.join().unwrap();
        let (id, _answer) = rx.recv().unwrap();
        assert!(open.get(id).is_none());
        assert_eq!(open.get(second).as_deref(), Some(&"second"));
    }

    #[test]
    fn ids_are_not_given_twice() {
        let open: Registry<u8> = Registry::default();
        let first = open.next_id();
        open.insert(first, 1);
        open.remove(first);
        assert_ne!(open.next_id(), first);
    }

    #[test]
    fn a_handle_keeps_no_registry_alive_and_finds_nothing_once_the_object_is_gone() {
        // SAFETY: Nothing here touches AppKit, and the leaked handle is never dropped on this thread.
        let mtm = unsafe { MainThreadMarker::new_unchecked() };
        let open: Rc<Registry<Retained<objc2_foundation::NSObject>>> = Rc::default();
        let id = open.next_id();
        open.insert(id, objc2_foundation::NSObject::new());
        let handle: &Handle<_> = Box::leak(Box::new(Handle::new(&open, id, mtm)));
        assert_eq!(handle.id(), id);
        assert_eq!(Rc::strong_count(&open), 1);
        open.remove(id);
        assert!(handle.get().is_none());
    }
}
