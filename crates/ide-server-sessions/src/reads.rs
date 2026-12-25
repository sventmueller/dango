//! When a session's feeds are read (E430, E471): one read at a time, which news during it only repeats; after one that
//! failed the next waits for a pause, the pauses growing, and after an answer the app cannot read none follows until
//! the session is joined again.

use ide_session::SubscriberId;

use super::backoff::Backoff;
use super::rejoins::Follows;

/// The reads of one session.
#[derive(Default)]
pub(super) struct Reads {
    state: State,
    /// Counts the reads, so a pause that was overtaken ends in nothing.
    round: u64,
    backoff: Backoff,
    /// The feeds that take the whole thread with the next read, as what they drained is lost (E427, F19).
    owed: Vec<SubscriberId>,
}

#[derive(Debug, PartialEq, Eq, Default)]
enum State {
    #[default]
    Idle,
    Running {
        /// Whether news came meanwhile.
        again: bool,
        /// Whether a rejoin learned meanwhile that the other side's answers cannot be read.
        unreadable: bool,
        /// The feeds that take the whole thread with this read.
        whole: Vec<SubscriberId>,
    },
    /// The last read failed, and the next waits for its pause.
    Pausing,
    /// An answer could not be read, so no read starts until the session is joined again.
    Unreadable,
}

/// What a read found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Found {
    Everything,
    /// A batch was missed, which the whole thread makes good at once.
    Gap,
    /// It failed; whether the connection still holds.
    Failed {
        connected: bool,
    },
    Unreadable,
}

impl Reads {
    /// Starts a read and names the feeds that take the whole thread with it; `None` while one runs, which another
    /// follows, while the next waits for its pause, which takes in what is new by then, or after an unreadable answer.
    pub(super) fn begin(&mut self) -> Option<&[SubscriberId]> {
        match &mut self.state {
            State::Running { again, .. } => {
                *again = true;
                return None;
            }
            State::Pausing | State::Unreadable => return None,
            State::Idle => {}
        }
        self.round += 1;
        self.state = State::Running {
            again: false,
            unreadable: false,
            whole: std::mem::take(&mut self.owed),
        };
        match &self.state {
            State::Running { whole, .. } => Some(whole),
            State::Idle | State::Pausing | State::Unreadable => None,
        }
    }

    /// The next read takes the whole thread for `feed`; whether the read under way did not already, so the loss is new.
    pub(super) fn owe(&mut self, feed: SubscriberId) -> bool {
        if !self.owed.contains(&feed) {
            self.owed.push(feed);
        }
        !matches!(&self.state, State::Running { whole, .. } if whole.contains(&feed))
    }

    /// The read under way `found` this; what follows.
    pub(super) fn end(&mut self, found: Found) -> Follows {
        let (again, unreadable) = match std::mem::take(&mut self.state) {
            State::Running { again, unreadable, .. } => (again, unreadable),
            State::Idle | State::Pausing => (false, false),
            State::Unreadable => (false, true),
        };
        if unreadable {
            self.state = State::Unreadable;
            return Follows::Nothing;
        }
        match found {
            Found::Everything => {
                self.backoff = Backoff::default();
                if again { Follows::Now } else { Follows::Nothing }
            }
            Found::Gap => Follows::Now,
            Found::Failed { connected: true } => {
                self.state = State::Pausing;
                Follows::Later(self.backoff.next_pause(), self.round)
            }
            Found::Failed { connected: false } => Follows::Nothing,
            Found::Unreadable => {
                self.state = State::Unreadable;
                Follows::Nothing
            }
        }
    }

    /// Whether the pause after round `round` still holds the next read back, which it no longer does then.
    pub(super) fn pause_over(&mut self, round: u64) -> bool {
        let due = self.state == State::Pausing && self.round == round;
        if due {
            self.state = State::Idle;
        }
        due
    }

    /// The other side's answers cannot be read, so none is asked for.
    pub(super) fn unreadable(&mut self) {
        match &mut self.state {
            State::Running { unreadable, .. } => *unreadable = true,
            State::Idle | State::Pausing | State::Unreadable => self.state = State::Unreadable,
        }
    }

    /// The session is joined anew with whole snapshots, so nothing is owed and nothing holds a read back.
    pub(super) fn joined(&mut self) {
        match &mut self.state {
            State::Running { unreadable, .. } => *unreadable = false,
            State::Idle | State::Pausing | State::Unreadable => self.state = State::Idle,
        }
        self.backoff = Backoff::default();
        self.owed.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOST: Found = Found::Failed { connected: true };

    fn feed(n: u64) -> SubscriberId {
        serde_json::from_value(serde_json::json!(n)).expect("a subscriber's number")
    }

    fn pause(after: Follows) -> (u64, u64) {
        match after {
            Follows::Later(pause, round) => (pause.as_secs(), round),
            other => panic!("another read later, not {other:?}"),
        }
    }

    #[test]
    fn failed_reads_go_further_and_further_apart_whatever_news_comes_until_one_succeeds() {
        let mut reads = Reads::default();
        let mut pauses = Vec::new();
        for _ in 0..8 {
            assert!(reads.begin().is_some());
            assert!(reads.begin().is_none(), "news while it runs");
            let (seconds, round) = pause(reads.end(LOST));
            pauses.push(seconds);
            assert!(reads.begin().is_none(), "news in the pause starts no read");
            assert!(!reads.pause_over(round + 1), "another round's pause");
            assert!(reads.pause_over(round) && !reads.pause_over(round));
        }
        assert_eq!(pauses, [1, 2, 4, 8, 16, 32, 60, 60]);
        assert!(reads.begin().is_some());
        assert_eq!(reads.end(Found::Everything), Follows::Nothing);
        assert!(reads.begin().is_some());
        assert_eq!(pause(reads.end(LOST)).0, 1, "from the shortest after one succeeded");
    }

    #[test]
    fn after_an_unreadable_answer_no_news_reads_until_the_session_is_joined_again() {
        let mut reads = Reads::default();
        assert!(reads.begin().is_some());
        assert!(reads.begin().is_none());
        assert_eq!(reads.end(Found::Unreadable), Follows::Nothing, "despite the news");
        for _ in 0..3 {
            assert!(reads.begin().is_none());
        }
        reads.joined();
        assert!(reads.begin().is_some());
    }

    #[test]
    fn a_feed_takes_the_whole_thread_with_the_next_read_and_a_loss_in_that_one_is_not_new() {
        let mut reads = Reads::default();
        assert_eq!(reads.begin(), Some(&[][..]));
        assert!(reads.owe(feed(1)) && reads.owe(feed(1)));
        assert_eq!(reads.end(Found::Gap), Follows::Now);
        assert_eq!(reads.begin(), Some(&[feed(1)][..]), "once");
        assert!(!reads.owe(feed(1)), "the whole thread left a gap too");
        assert!(reads.owe(feed(2)));
        let (_, round) = pause(reads.end(LOST));
        assert!(reads.pause_over(round));
        assert_eq!(reads.begin(), Some(&[feed(1), feed(2)][..]), "owed over the pause");
        assert_eq!(reads.end(Found::Everything), Follows::Nothing);
        assert_eq!(reads.begin(), Some(&[][..]));
    }

    #[test]
    fn a_connection_that_went_and_a_session_joined_meanwhile_leave_no_read_to_the_pause() {
        let mut reads = Reads::default();
        reads.begin();
        assert_eq!(reads.end(Found::Failed { connected: false }), Follows::Nothing);
        assert!(
            reads.begin().is_some(),
            "nothing holds the reads of the next connection back"
        );
        let (_, round) = pause(reads.end(LOST));
        reads.joined();
        assert!(!reads.pause_over(round));
    }

    #[test]
    fn a_read_under_way_as_a_rejoin_learned_that_nothing_can_be_read_is_the_last() {
        for found in [Found::Everything, Found::Gap, LOST, Found::Unreadable] {
            let mut reads = Reads::default();
            reads.begin();
            assert!(reads.begin().is_none(), "news while it runs");
            reads.unreadable();
            assert_eq!(reads.end(found), Follows::Nothing, "{found:?}");
            assert!(reads.begin().is_none());
            reads.joined();
            assert!(reads.begin().is_some());
        }
    }

    #[test]
    fn a_session_joined_while_a_read_runs_keeps_the_news_that_came_meanwhile() {
        let mut reads = Reads::default();
        reads.begin();
        assert!(reads.begin().is_none());
        reads.unreadable();
        reads.joined();
        assert!(reads.begin().is_none(), "one at a time");
        assert_eq!(reads.end(Found::Everything), Follows::Now);
        reads.unreadable();
        reads.joined();
        assert!(reads.begin().is_some(), "nothing holds the next one back");
    }
}
