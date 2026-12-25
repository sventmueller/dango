//! When the list of a remote workspace's tabs is read again, and whether one that came is still the newest.

/// The reads of one remote workspace's list, one at a time, so an older list never follows a newer one.
#[derive(Debug, Default)]
pub struct ListReads {
    state: State,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum State {
    #[default]
    Idle,
    /// A read is due once the starts whose answers are on the way are over.
    Due,
    UnderWay {
        turn: u64,
        /// The bindings' [`super::Bindings::epoch`] as the read went out.
        asked_at: u64,
        /// Whether another was asked for meanwhile.
        again: bool,
    },
}

/// What becomes of a list that came.
#[derive(Debug, PartialEq, Eq)]
pub enum Came {
    /// It is the newest.
    Follow,
    /// Tabs were bound or started since it was asked for, so it is read again.
    Again,
    /// It belongs to a read nobody waits for any more.
    Late,
}

impl ListReads {
    /// Starts the read `turn` at the bindings' `epoch`; `false` while it has to wait.
    pub fn begin(&mut self, turn: u64, epoch: u64, is_busy: bool) -> bool {
        match &mut self.state {
            State::UnderWay { again, .. } => {
                *again = true;
                false
            }
            State::Idle | State::Due if is_busy => {
                self.state = State::Due;
                false
            }
            State::Idle | State::Due => {
                self.state = State::UnderWay {
                    turn,
                    asked_at: epoch,
                    again: false,
                };
                true
            }
        }
    }

    /// What becomes of the list the read `turn` brought, the bindings being at `epoch` now.
    pub fn end(&mut self, turn: u64, epoch: u64, is_busy: bool) -> Came {
        match self.state {
            State::UnderWay {
                turn: waited,
                asked_at,
                again,
            } if waited == turn => {
                let newest = asked_at == epoch && !is_busy;
                self.state = if again || !newest { State::Due } else { State::Idle };
                if newest { Came::Follow } else { Came::Again }
            }
            State::Idle | State::Due | State::UnderWay { .. } => Came::Late,
        }
    }

    /// Whether another read is due and none under way, which is noted as taken.
    pub fn take_due(&mut self) -> bool {
        let due = self.state == State::Due;
        if due {
            self.state = State::Idle;
        }
        due
    }

    /// Whether a list is on its way.
    pub fn is_under_way(&self) -> bool {
        matches!(self.state, State::UnderWay { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_asked_for_before_a_newer_one_is_never_followed_after_it() {
        let mut reads = ListReads::default();
        assert!(reads.begin(1, 5, false));
        assert!(!reads.begin(2, 5, false), "one at a time");
        assert!(!reads.take_due(), "not before the first one ended");
        assert_eq!(reads.end(1, 5, false), Came::Follow);
        assert!(reads.take_due() && !reads.take_due(), "and the other after it, once");
        assert!(reads.begin(3, 5, false));
        assert_eq!(reads.end(1, 5, false), Came::Late);
        assert_eq!(reads.end(3, 6, false), Came::Again, "a tab was bound since");
        assert!(reads.take_due());
    }

    #[test]
    fn a_list_waits_for_the_starts_whose_answers_are_on_the_way() {
        let mut reads = ListReads::default();
        assert!(!reads.begin(1, 5, true));
        assert!(!reads.is_under_way());
        assert!(reads.begin(2, 5, false), "it is the one that was due");
        assert_eq!(reads.end(2, 5, false), Came::Follow);
        assert!(!reads.take_due());
        assert!(reads.begin(3, 5, false));
        assert_eq!(reads.end(3, 5, true), Came::Again);
        assert!(reads.take_due());
    }

    #[test]
    fn a_read_for_a_workspace_listed_anew_is_late() {
        let mut anew = ListReads::default();
        assert_eq!(anew.end(1, 5, false), Came::Late);
    }
}
