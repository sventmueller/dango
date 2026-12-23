//! The requests of an agent that wait for the user, by the id the user's answer names them with.

use std::collections::HashMap;

use ide_thread::{RequestState, Status, Update};

/// What a path keeps of a request to answer it.
pub trait Ask {
    /// The key of the thread entry that shows the request.
    fn key(&self) -> &str;
}

/// The update that ends the entry `key` of a request nobody waits for anymore.
pub fn withdrawn(key: impl Into<String>) -> Update {
    Update::Resolve {
        key: key.into(),
        state: RequestState::Withdrawn,
    }
}

/// The open requests of a session. One leaves when it is taken for its answer or withdrawn, and whoever takes the
/// last one asks [`Asks::resumed`] how the thread goes on.
#[derive(Debug, Clone)]
pub struct Asks<A> {
    open: HashMap<String, A>,
}

impl<A> Default for Asks<A> {
    fn default() -> Self {
        Asks { open: HashMap::new() }
    }
}

impl<A: Ask> Asks<A> {
    /// Lets the request `id` wait.
    pub fn insert(&mut self, id: impl Into<String>, ask: A) {
        self.open.insert(id.into(), ask);
    }

    /// Lets the request `id` wait unless it does already, as an agent may tell of one again.
    pub fn keep(&mut self, id: impl Into<String>, ask: A) {
        self.open.entry(id.into()).or_insert(ask);
    }

    pub fn get(&self, id: &str) -> Option<&A> {
        self.open.get(id)
    }

    /// Every open request with its id.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &A)> {
        self.open.iter().map(|(id, ask)| (id.as_str(), ask))
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut A> {
        self.open.get_mut(id)
    }

    pub fn contains(&self, id: &str) -> bool {
        self.open.contains_key(id)
    }

    pub fn len(&self) -> usize {
        self.open.len()
    }

    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    /// Takes the request `id` out, for whoever answers it.
    pub fn take(&mut self, id: &str) -> Option<A> {
        self.open.remove(id)
    }

    /// Takes the requests out that `which` picks, in the order of their ids.
    pub fn take_where(&mut self, mut which: impl FnMut(&A) -> bool) -> Vec<(String, A)> {
        let mut taken: Vec<(String, A)> = self.open.extract_if(|_, ask| which(ask)).collect();
        taken.sort_by(|(a, _), (b, _)| a.cmp(b));
        taken
    }

    /// Withdraws the requests that `which` picks; what the thread shows of it.
    pub fn withdraw(&mut self, which: impl FnMut(&A) -> bool) -> Vec<Update> {
        let taken = self.take_where(which);
        taken.iter().map(|(_, ask)| withdrawn(ask.key())).collect()
    }

    /// How a thread that shows `status` goes on after a request left: it works again, or rests when `turn_over`.
    /// `None` while another request waits or the thread shows no waiting.
    pub fn resumed(&self, status: Status, turn_over: bool) -> Option<Update> {
        let goes_on = self.is_empty() && status == Status::RequiresAction;
        goes_on.then(|| Update::Status(if turn_over { Status::Idle } else { Status::Running }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    struct Asked(&'static str);

    impl Ask for Asked {
        fn key(&self) -> &str {
            self.0
        }
    }

    #[test]
    fn a_request_waits_until_it_is_taken_once_and_one_told_again_stays_the_first() {
        let mut asks = Asks::default();
        asks.insert("p1", Asked("k1"));
        asks.keep("p1", Asked("again"));
        assert!(asks.contains("p1") && asks.len() == 1);
        assert_eq!(asks.get("p1"), Some(&Asked("k1")));
        assert_eq!(asks.take("p1"), Some(Asked("k1")));
        assert_eq!(asks.take("p1"), None, "an answer finds it once");
    }

    #[test]
    fn withdrawing_ends_the_entries_picked_and_leaves_the_others() {
        let mut asks = Asks::default();
        for (id, key) in [("p2", "k2"), ("p1", "k1"), ("p3", "other")] {
            asks.insert(id, Asked(key));
        }
        let updates = asks.withdraw(|ask| ask.0.starts_with('k'));
        assert_eq!(updates, [withdrawn("k1"), withdrawn("k2")]);
        assert_eq!(asks.len(), 1);
        assert!(asks.contains("p3"));
    }

    #[test]
    fn the_thread_goes_on_only_after_the_last_request_and_only_from_waiting() {
        let mut asks = Asks::default();
        asks.insert("p1", Asked("k1"));
        assert_eq!(asks.resumed(Status::RequiresAction, false), None);
        asks.take("p1");
        let goes_on = |status, over| asks.resumed(status, over);
        assert_eq!(
            goes_on(Status::RequiresAction, false),
            Some(Update::Status(Status::Running))
        );
        assert_eq!(
            goes_on(Status::RequiresAction, true),
            Some(Update::Status(Status::Idle))
        );
        assert_eq!(goes_on(Status::Idle, false), None, "a turn that ended set it already");
    }
}
