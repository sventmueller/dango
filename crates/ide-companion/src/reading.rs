//! What the reads of an open thread came to: each read carries the session and generation it was asked for, so one
//! that ends after the screen moved to another session is dropped (E417), and the screen tells an empty thread from one
//! it could not reach or read, keeping the last view it verified (E419).

use crate::Taken;

/// What the last read of a thread came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Outcome {
    /// No read ended yet.
    #[default]
    Pending,
    /// The read confirmed or changed what shows.
    Current,
    /// The thread has no record, so it is empty or not written yet.
    Missing,
    /// The read found an older revision than the one that shows.
    Older,
    /// Neither the server nor iCloud answered.
    Unreachable,
    /// The records came but cannot be read.
    Unreadable,
}

impl Outcome {
    /// What `taken`, a read's result, or no result when the read failed, comes to.
    pub fn of(taken: Option<&Taken>) -> Outcome {
        match taken {
            None => Outcome::Unreachable,
            Some(Taken::Changed(_) | Taken::Unchanged) => Outcome::Current,
            Some(Taken::Missing) => Outcome::Missing,
            Some(Taken::Older) => Outcome::Older,
            Some(Taken::Unreadable) => Outcome::Unreadable,
            Some(Taken::Whole) => Outcome::Pending,
        }
    }

    /// Whether the read confirmed what the screen shows as the thread's state now.
    pub fn verified(self) -> bool {
        matches!(self, Outcome::Current | Outcome::Missing)
    }
}

/// The session and generation a read was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    session: String,
    generation: u64,
}

/// The reads of one thread screen.
#[derive(Debug, Default)]
pub struct Reads {
    generation: u64,
    outcome: Outcome,
    /// Why the last read could not reach the thread, in the user's words, when iCloud said.
    why: Option<String>,
}

impl Reads {
    /// The tag of a read of `session` that starts now.
    pub fn begin(&self, session: &str) -> Tag {
        Tag {
            session: session.to_owned(),
            generation: self.generation,
        }
    }

    /// The screen shows another session from now on: reads begun before are stale.
    pub fn rebound(&mut self) {
        self.generation += 1;
        self.outcome = Outcome::Pending;
    }

    /// Whether a read tagged `tag` still counts while the screen shows `session`.
    pub fn current(&self, tag: &Tag, session: &str) -> bool {
        tag.generation == self.generation && tag.session == session
    }

    /// Notes what the last read came to.
    pub fn ended(&mut self, outcome: Outcome) {
        if outcome != Outcome::Pending {
            self.outcome = outcome;
            self.why = None;
        }
    }

    /// Notes that the last read reached neither the server nor iCloud, for the reason `why` when known.
    pub fn unreached(&mut self, why: Option<String>) {
        self.outcome = Outcome::Unreachable;
        self.why = why;
    }

    pub fn outcome(&self) -> Outcome {
        self.outcome
    }

    pub fn why(&self) -> Option<&str> {
        self.why.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_begun_before_a_rebind_no_longer_counts() {
        let mut reads = Reads::default();
        let before = reads.begin("m.1.0-c00ff");
        assert!(reads.current(&before, "m.1.0-c00ff"));
        reads.rebound();
        assert!(!reads.current(&before, "m.1.0-a2"), "the old session's read");
        assert!(
            !reads.current(&before, "m.1.0-c00ff"),
            "the old generation even under the same id"
        );
        let after = reads.begin("m.1.0-a2");
        assert!(reads.current(&after, "m.1.0-a2"));
    }

    #[test]
    fn the_last_outcome_stays_until_a_read_says_more() {
        let mut reads = Reads::default();
        assert_eq!(reads.outcome(), Outcome::Pending);
        reads.unreached(Some("offline".into()));
        assert_eq!((reads.outcome(), reads.why()), (Outcome::Unreachable, Some("offline")));
        reads.ended(Outcome::of(None));
        assert_eq!((reads.outcome(), reads.why()), (Outcome::Unreachable, None));
        reads.ended(Outcome::of(Some(&Taken::Whole)));
        assert_eq!(
            reads.outcome(),
            Outcome::Unreachable,
            "a read that asks for more says nothing yet"
        );
        reads.ended(Outcome::of(Some(&Taken::Unchanged)));
        assert!(reads.outcome().verified());
        for (taken, verified) in [
            (Taken::Missing, true),
            (Taken::Older, false),
            (Taken::Unreadable, false),
        ] {
            assert_eq!(Outcome::of(Some(&taken)).verified(), verified, "{taken:?}");
        }
        reads.rebound();
        assert_eq!(reads.outcome(), Outcome::Pending);
    }
}
