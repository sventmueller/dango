//! The window's running sessions, and which of them an adapter started beneath another.

use std::cell::RefCell;

use ide_dap::Session;

struct Link {
    id: u64,
    session: Session,
    /// The session it runs beneath, if the adapter started it under another.
    parent: Option<u64>,
}

/// The running sessions in the order they came.
#[derive(Default)]
pub(crate) struct Running(RefCell<Vec<Link>>);

impl Running {
    /// Keeps `session`, beneath `parent` if the adapter started it under another; one that is known stays as it is.
    pub(crate) fn add(&self, session: Session, parent: Option<u64>) {
        let id = session.id().get();
        let mut links = self.0.borrow_mut();
        if !links.iter().any(|link| link.id == id) {
            links.push(Link { id, session, parent });
        }
    }

    pub(crate) fn remove(&self, id: u64) {
        self.0.borrow_mut().retain(|link| link.id != id);
    }

    pub(crate) fn get(&self, id: u64) -> Option<Session> {
        let links = self.0.borrow();
        links.iter().find(|link| link.id == id).map(|link| link.session.clone())
    }

    pub(crate) fn all(&self) -> Vec<Session> {
        self.0.borrow().iter().map(|link| link.session.clone()).collect()
    }

    /// The sessions that are not beneath another; the adapter passes their breakpoints on to the children.
    pub(crate) fn top(&self) -> Vec<Session> {
        let links = self.0.borrow();
        let top = links.iter().filter(|link| link.parent.is_none());
        top.map(|link| link.session.clone()).collect()
    }

    /// The session `id` runs beneath.
    pub(crate) fn parent_of(&self, id: u64) -> Option<u64> {
        self.0.borrow().iter().find(|link| link.id == id)?.parent
    }

    /// The session the user started that `id` is beneath, or `id` itself when it is beneath none.
    pub(crate) fn top_of(&self, id: u64) -> u64 {
        top_by(id, |id| self.parent_of(id))
    }
}

/// The session `id` is beneath, following `parent_of` up.
fn top_by(id: u64, parent_of: impl Fn(u64) -> Option<u64>) -> u64 {
    let mut top = id;
    while let Some(parent) = parent_of(top) {
        top = parent;
    }
    top
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parents(links: &[(u64, u64)]) -> impl Fn(u64) -> Option<u64> + '_ {
        |id| links.iter().find(|(child, _)| *child == id).map(|(_, parent)| *parent)
    }

    #[test]
    fn a_session_beneath_none_is_its_own_top() {
        assert_eq!(top_by(4, parents(&[])), 4);
        assert_eq!(top_by(4, parents(&[(5, 4)])), 4);
    }

    #[test]
    fn a_child_session_of_a_child_session_finds_the_one_the_user_started() {
        let links = [(3, 2), (2, 1), (9, 8)];
        assert_eq!(top_by(3, parents(&links)), 1);
        assert_eq!(top_by(2, parents(&links)), 1);
        assert_eq!(top_by(9, parents(&links)), 8);
    }
}
