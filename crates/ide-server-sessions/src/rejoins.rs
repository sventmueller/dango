//! When a session is joined again (E456): one rejoin of it at a time, and after one that failed while its connection
//! holds another, the pauses growing, as nothing else would bring the session back. They grow on over a reconnect, as
//! what the rejoin asked for may have ended the connection (E471).

use std::time::Duration;

use super::backoff::Backoff;

/// The rejoins of one session.
#[derive(Default)]
pub(super) struct Rejoins {
    state: State,
    /// Counts the rejoins, so a pause another one overtook ends in nothing.
    round: u64,
    backoff: Backoff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum State {
    #[default]
    Idle,
    Running {
        /// Whether another was asked for meanwhile.
        again: bool,
    },
    /// The last one failed, and the next waits for its pause.
    Pausing,
}

/// How a rejoin went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Went {
    /// The session is joined.
    Joined,
    /// Another rejoin tells nothing new: the server runs the session no more or does not understand the app.
    Final,
    /// It failed; whether the connection still holds.
    Failed { connected: bool },
}

/// What follows a rejoin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Follows {
    Nothing,
    /// Another at once.
    Now,
    /// Another after this pause, if [`Rejoins::is_due`] still says so of this round then.
    Later(Duration, u64),
}

impl Rejoins {
    /// Whether a rejoin is to start now; one under way only notes that another is due after it.
    pub(super) fn begin(&mut self) -> bool {
        if let State::Running { again } = &mut self.state {
            *again = true;
            return false;
        }
        self.state = State::Running { again: false };
        self.round += 1;
        true
    }

    /// The pauses start from the shortest, as the user wants the session joined now.
    pub(super) fn afresh(&mut self) {
        self.backoff = Backoff::default();
    }

    /// Whether the session is still to be joined: a rejoin runs, or none since one failed has joined it.
    pub(super) fn is_open(&self) -> bool {
        matches!(self.state, State::Running { .. }) || !self.backoff.is_unused()
    }

    /// The rejoin under way `went` so; what follows.
    pub(super) fn end(&mut self, went: Went) -> Follows {
        let again = std::mem::take(&mut self.state) == (State::Running { again: true });
        match went {
            Went::Final => {
                self.afresh();
                Follows::Nothing
            }
            _ if again => Follows::Now,
            Went::Joined => {
                self.afresh();
                Follows::Nothing
            }
            Went::Failed { connected } => {
                let pause = self.backoff.next_pause();
                if !connected {
                    return Follows::Nothing;
                }
                self.state = State::Pausing;
                Follows::Later(pause, self.round)
            }
        }
    }

    /// Whether the rejoin planned after round `round` is still the next one.
    pub(super) fn is_due(&self, round: u64) -> bool {
        self.state == State::Pausing && self.round == round
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOST: Went = Went::Failed { connected: true };

    fn pause(after: Follows) -> u64 {
        match after {
            Follows::Later(pause, _) => pause.as_secs(),
            other => panic!("another rejoin later, not {other:?}"),
        }
    }

    #[test]
    fn failed_rejoins_go_again_further_and_further_apart_until_one_joins() {
        let mut rejoins = Rejoins::default();
        let mut pauses = Vec::new();
        for _ in 0..8 {
            assert!(rejoins.begin());
            pauses.push(pause(rejoins.end(LOST)));
        }
        assert_eq!(pauses, [1, 2, 4, 8, 16, 32, 60, 60]);
        rejoins.begin();
        assert_eq!(rejoins.end(Went::Joined), Follows::Nothing);
        rejoins.begin();
        assert_eq!(pause(rejoins.end(LOST)), 1, "from the shortest after it joined");
        rejoins.afresh();
        rejoins.begin();
        assert_eq!(pause(rejoins.end(LOST)), 1, "and when the user asks");
    }

    #[test]
    fn a_rejoin_its_connection_went_with_leaves_the_session_open_and_the_pauses_growing() {
        let mut rejoins = Rejoins::default();
        assert!(!rejoins.is_open(), "joined with its start");
        for expected in [2, 8] {
            rejoins.begin();
            assert!(rejoins.is_open());
            assert_eq!(rejoins.end(Went::Failed { connected: false }), Follows::Nothing);
            assert!(rejoins.is_open(), "the next connection joins it (E471)");
            rejoins.begin();
            assert_eq!(pause(rejoins.end(LOST)), expected);
        }
        rejoins.begin();
        rejoins.end(Went::Joined);
        assert!(!rejoins.is_open());
        rejoins.begin();
        rejoins.end(LOST);
        rejoins.begin();
        rejoins.end(Went::Final);
        assert!(!rejoins.is_open(), "nothing is left to join");
    }

    #[test]
    fn no_rejoin_overlaps_another_and_one_asked_for_meanwhile_follows_once() {
        let mut rejoins = Rejoins::default();
        assert!(rejoins.begin());
        assert!(!rejoins.begin() && !rejoins.begin());
        assert_eq!(rejoins.end(LOST), Follows::Now, "at once, without a pause");
        assert!(rejoins.begin());
        assert!(!rejoins.is_due(2), "it runs");
        assert_eq!(rejoins.end(Went::Joined), Follows::Nothing);
        assert!(!rejoins.is_due(2), "no pause runs");
    }

    #[test]
    fn a_pause_another_rejoin_overtook_ends_in_nothing() {
        let mut rejoins = Rejoins::default();
        rejoins.begin();
        let Follows::Later(_, first) = rejoins.end(LOST) else {
            panic!("another rejoin later");
        };
        assert!(rejoins.is_due(first));
        rejoins.afresh();
        assert!(
            rejoins.is_due(first),
            "the user's wish starts the pauses anew and ends none"
        );
        rejoins.begin();
        rejoins.end(LOST);
        assert!(!rejoins.is_due(first));
    }

    #[test]
    fn nothing_follows_where_the_session_is_gone_or_the_connection_itself_is() {
        let mut rejoins = Rejoins::default();
        rejoins.begin();
        rejoins.begin();
        assert_eq!(rejoins.end(Went::Final), Follows::Nothing);
        rejoins.begin();
        assert_eq!(
            rejoins.end(Went::Failed { connected: false }),
            Follows::Nothing,
            "its reconnect joins every session again"
        );
    }
}
