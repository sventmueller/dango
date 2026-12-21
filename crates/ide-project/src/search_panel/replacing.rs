//! Replacements in the order the user asked for them (E322, E328): each waits for its paths to be resolved off the
//! main thread, and none applies before every earlier one applied or failed, however late their answers come.

use std::collections::BTreeMap;

/// One replacement: what it does, and once its paths are resolved, where; `None` there when resolving failed.
struct Entry<J, M> {
    job: J,
    resolved: Option<Option<M>>,
}

/// The replacements asked for and not yet applied, by their ticket.
pub struct Replacing<J, M> {
    next: u64,
    running: Option<u64>,
    waiting: BTreeMap<u64, Entry<J, M>>,
}

impl<J, M> Default for Replacing<J, M> {
    fn default() -> Self {
        Replacing {
            next: 1,
            running: None,
            waiting: BTreeMap::new(),
        }
    }
}

/// A replacement whose turn came.
pub struct Due<J, M> {
    pub ticket: u64,
    /// What it does.
    pub job: J,
    /// Where, or `None` when resolving its paths failed.
    pub resolved: Option<M>,
}

impl<J, M> Replacing<J, M> {
    /// Queues `job`, whose paths are about to be resolved; its ticket.
    pub fn ask(&mut self, job: J) -> u64 {
        let ticket = self.next;
        self.next += 1;
        self.waiting.insert(ticket, Entry { job, resolved: None });
        ticket
    }

    /// The paths of `ticket` were resolved as `resolved`, `None` when that failed; an answer for a ticket no longer
    /// waiting, is dropped.
    pub fn resolved(&mut self, ticket: u64, resolved: Option<M>) {
        if let Some(entry) = self.waiting.get_mut(&ticket) {
            entry.resolved = Some(resolved);
        }
    }

    /// Starts the earliest resolved replacement once the previous one has finished applying.
    pub fn next_due(&mut self) -> Option<Due<J, M>> {
        if self.running.is_some() {
            return None;
        }
        let entry = self.waiting.first_entry()?;
        entry.get().resolved.as_ref()?;
        let ticket = *entry.key();
        let Entry { job, resolved } = entry.remove();
        self.running = Some(ticket);
        Some(Due {
            ticket,
            job,
            resolved: resolved.flatten(),
        })
    }

    /// Puts `job` of `ticket`, just taken as due, back first to have its paths resolved again, as when the open
    /// documents changed meanwhile.
    pub fn again(&mut self, ticket: u64, job: J) {
        if self.finish(ticket) {
            self.waiting.insert(ticket, Entry { job, resolved: None });
        }
    }

    /// Releases the next replacement after the running one applied or failed.
    pub fn finish(&mut self, ticket: u64) -> bool {
        if self.running != Some(ticket) {
            return false;
        }
        self.running = None;
        true
    }

    pub fn is_empty(&self) -> bool {
        self.running.is_none() && self.waiting.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn due(replacing: &mut Replacing<&'static str, u32>) -> Vec<(&'static str, Option<u32>)> {
        std::iter::from_fn(|| {
            let due = replacing.next_due()?;
            assert!(replacing.finish(due.ticket));
            Some((due.job, due.resolved))
        })
        .collect()
    }

    #[test]
    fn a_resolved_replacement_waits_for_the_previous_write() {
        let mut replacing = Replacing::default();
        let first = replacing.ask("first");
        let second = replacing.ask("second");
        replacing.resolved(first, Some(1));
        assert_eq!(replacing.next_due().unwrap().ticket, first);
        replacing.resolved(second, Some(2));
        assert!(replacing.next_due().is_none());
        assert!(!replacing.finish(second));
        assert!(replacing.next_due().is_none());
        assert!(replacing.finish(first));
        assert_eq!(replacing.next_due().unwrap().ticket, second);
        assert!(!replacing.is_empty());
        assert!(replacing.finish(second));
        assert!(replacing.is_empty());
    }

    #[test]
    fn a_late_answer_holds_back_the_replacements_asked_for_after_it() {
        let mut replacing = Replacing::default();
        let first = replacing.ask("first");
        let second = replacing.ask("second");
        replacing.resolved(second, Some(2));
        assert!(due(&mut replacing).is_empty(), "the second waits for the first");
        replacing.resolved(first, Some(1));
        assert_eq!(due(&mut replacing), [("first", Some(1)), ("second", Some(2))]);
        assert!(replacing.is_empty());
    }

    #[test]
    fn a_failed_resolution_comes_due_once_without_paths_and_lets_the_next_go() {
        let mut replacing = Replacing::default();
        let first = replacing.ask("first");
        let second = replacing.ask("second");
        replacing.resolved(first, None);
        replacing.resolved(second, Some(2));
        assert_eq!(due(&mut replacing), [("first", None), ("second", Some(2))]);
        replacing.resolved(first, Some(1));
        assert!(
            due(&mut replacing).is_empty(),
            "a late answer for a finished ticket is dropped"
        );
    }

    #[test]
    fn a_replacement_put_back_stays_first_until_its_paths_are_resolved_again() {
        let mut replacing = Replacing::default();
        let first = replacing.ask("first");
        let second = replacing.ask("second");
        replacing.resolved(first, Some(1));
        replacing.resolved(second, Some(2));
        let taken = replacing.next_due().unwrap();
        assert_eq!(taken.ticket, first);
        replacing.again(taken.ticket, taken.job);
        assert!(
            due(&mut replacing).is_empty(),
            "the second waits behind the first again"
        );
        replacing.resolved(first, Some(10));
        assert_eq!(due(&mut replacing), [("first", Some(10)), ("second", Some(2))]);
    }
}
