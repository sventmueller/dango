//! Reads on another thread that a view asks for again and again (E524): what arrives belongs to the source it was read
//! from, an answer for a source left meanwhile counts for nothing, and one read runs at a time, however often it is
//! asked for. It knows no view and no thread; the caller starts the work and hands back the [`Ticket`].
//!
//! ```
//! use ide_ui_common::reading::{Ended, Reading};
//!
//! let mut reading = Reading::new("local");
//! let first = reading.begin().expect("nothing runs yet");
//! assert!(reading.begin().is_none());
//! assert_eq!(reading.end(&first), Ended::Current { again: true });
//!
//! let late = reading.begin().expect("the first one ended");
//! reading.point_at("production");
//! let now = reading.begin().expect("the read of the old source is no hindrance");
//! assert_eq!(reading.end(&late), Ended::Stale);
//! assert_eq!(reading.end(&now), Ended::Current { again: false });
//! ```

/// One read under way: what it reads, and which of the reads it is.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use = "a read that does not end keeps every later one waiting"]
pub struct Ticket<S> {
    source: S,
    serial: u64,
}

impl<S> Ticket<S> {
    /// What the read is of.
    pub fn source(&self) -> &S {
        &self.source
    }
}

/// What the end of a read means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// The source changed or the read was given up meanwhile: its answer is dropped.
    Stale,
    /// The answer is the source's; `again` where another read was asked for while this one ran, which the caller
    /// starts now.
    Current { again: bool },
}

/// The reads of one source, one at a time.
#[derive(Debug, Clone, Default)]
pub struct Reading<S> {
    source: S,
    serial: u64,
    state: State,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum State {
    #[default]
    Idle,
    Running {
        again: bool,
    },
}

impl<S: Clone + PartialEq> Reading<S> {
    pub fn new(source: S) -> Reading<S> {
        Reading {
            source,
            serial: 0,
            state: State::Idle,
        }
    }

    pub fn source(&self) -> &S {
        &self.source
    }

    /// Reads `source` from now on; whether that is another one, whose reader then drops what it holds of the old one.
    pub fn point_at(&mut self, source: S) -> bool {
        if self.source == source {
            return false;
        }
        self.source = source;
        self.abandon();
        true
    }

    /// Starts a read, or with `None` notes that one is wanted after the one that runs.
    pub fn begin(&mut self) -> Option<Ticket<S>> {
        if let State::Running { again } = &mut self.state {
            *again = true;
            return None;
        }
        self.serial += 1;
        self.state = State::Running { again: false };
        Some(Ticket {
            source: self.source.clone(),
            serial: self.serial,
        })
    }

    /// Takes the end of the read `ticket`, with an answer or without.
    pub fn end(&mut self, ticket: &Ticket<S>) -> Ended {
        match self.state {
            State::Running { again } if ticket.serial == self.serial => {
                self.state = State::Idle;
                Ended::Current { again }
            }
            State::Running { .. } | State::Idle => Ended::Stale,
        }
    }

    /// Takes the end of the read `ticket` where nobody says when the source changes: with `now` the source by now, an
    /// answer of any other one is stale, and where nothing else runs then, the caller reads anew.
    pub fn end_at(&mut self, ticket: &Ticket<S>, now: S) -> Ended {
        self.point_at(now);
        self.end(ticket)
    }

    /// Gives up the read that runs, so its answer is stale and the next one may start at once.
    pub fn abandon(&mut self) {
        self.state = State::Idle;
        self.serial += 1;
    }

    pub fn is_running(&self) -> bool {
        self.state != State::Idle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_asked_for_while_one_runs_become_one_that_follows() {
        let mut reading = Reading::new(());
        let first = reading.begin().unwrap();
        assert!(reading.begin().is_none());
        assert!(reading.begin().is_none());
        assert_eq!(reading.end(&first), Ended::Current { again: true });
        let second = reading.begin().unwrap();
        assert_eq!(reading.end(&second), Ended::Current { again: false });
        assert!(!reading.is_running());
    }

    #[test]
    fn an_answer_is_stale_where_the_source_is_another_one_by_its_end() {
        let mut reading = Reading::new("a");
        let late = reading.begin().unwrap();
        assert_eq!(reading.end_at(&late, "b"), Ended::Stale);
        assert!(!reading.is_running(), "the caller reads anew");
        let now = reading.begin().unwrap();
        assert_eq!(now.source(), &"b");
        assert_eq!(reading.end_at(&now, "b"), Ended::Current { again: false });
    }

    #[test]
    fn an_answer_for_a_source_left_is_stale_even_after_coming_back_to_it() {
        let mut reading = Reading::new("a");
        let late = reading.begin().unwrap();
        assert!(reading.point_at("b"));
        assert!(reading.point_at("a"));
        assert_eq!(reading.end(&late), Ended::Stale);
        let now = reading.begin().unwrap();
        assert_eq!(reading.end(&late), Ended::Stale, "it does not end the read that runs");
        assert!(reading.is_running());
        assert_eq!(reading.end(&now), Ended::Current { again: false });
    }

    #[test]
    fn pointing_at_the_same_source_leaves_the_read_alone() {
        let mut reading = Reading::new("a");
        let ticket = reading.begin().unwrap();
        assert!(!reading.point_at("a"));
        assert_eq!(reading.end(&ticket), Ended::Current { again: false });
        assert_eq!(reading.end(&ticket), Ended::Stale, "a read ends once");
    }
}
