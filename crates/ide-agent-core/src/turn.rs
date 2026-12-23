//! The turn of a session as one state, for the paths whose server answers the request for a turn and tells of the
//! turn's beginning apart from that answer, in either order.

/// Where the session's own turn stands; `T` is what the server names a turn by.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Turn<T> {
    #[default]
    Idle,
    /// A message is being read for the turn it starts, so no other message starts one.
    Reserved {
        /// The user stopped the turn already.
        stop: bool,
    },
    /// The request is out, and the server neither answered it nor told of the turn.
    Starting {
        /// The key of the user's message that starts the turn.
        key: String,
        stop: bool,
    },
    /// The server took the request and has not told of the turn's beginning.
    Accepted {
        turn: T,
        stop: bool,
    },
    Running {
        turn: T,
    },
}

/// What waited for the beginning of a turn.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Awaited {
    /// The message whose request has no answer yet.
    pub key: Option<String>,
    /// Whether the user stopped the turn before it began.
    pub stop: bool,
}

impl<T> Turn<T> {
    /// Keeps the turn for a message that is still to be read; false while there is a turn already.
    pub fn reserve(&mut self) -> bool {
        let free = self.is_idle();
        if free {
            *self = Turn::Reserved { stop: false };
        }
        free
    }

    /// Gives a reserved turn back, as its message starts none.
    pub fn release(&mut self) {
        if matches!(self, Turn::Reserved { .. }) {
            *self = Turn::Idle;
        }
    }

    /// The request of message `key` goes out; false while another turn is on its way or runs.
    pub fn start(&mut self, key: &str) -> bool {
        let stop = match self {
            Turn::Idle => false,
            Turn::Reserved { stop } => *stop,
            Turn::Starting { .. } | Turn::Accepted { .. } | Turn::Running { .. } => return false,
        };
        *self = Turn::Starting {
            key: key.to_owned(),
            stop,
        };
        true
    }

    /// The server took the request of message `key`; false where its turn began or ended before the answer came.
    pub fn answered(&mut self, key: &str, turn: T) -> bool {
        match self {
            Turn::Starting { key: asked, stop } if asked == key => {
                *self = Turn::Accepted { turn, stop: *stop };
                true
            }
            _ => false,
        }
    }

    /// The request of message `key` failed; false where its turn began or ended all the same.
    pub fn refused(&mut self, key: &str) -> bool {
        let waits = matches!(self, Turn::Starting { key: asked, .. } if asked == key);
        if waits {
            *self = Turn::Idle;
        }
        waits
    }

    /// The server told of the beginning of `turn`, also of one this session did not ask for.
    pub fn started(&mut self, turn: T) {
        *self = Turn::Running { turn };
    }

    /// The server told of the end of a turn. One whose request has no answer yet stays, as the end is an older one's.
    pub fn ended(&mut self) -> Option<T> {
        match std::mem::take(self) {
            Turn::Accepted { turn, .. } | Turn::Running { turn } => Some(turn),
            waiting => {
                *self = waiting;
                None
            }
        }
    }

    /// The user stops a turn that has not begun; the session stops it once it does.
    pub fn stop_once_begun(&mut self) {
        match self {
            Turn::Reserved { stop } | Turn::Starting { stop, .. } | Turn::Accepted { stop, .. } => *stop = true,
            Turn::Idle | Turn::Running { .. } => {}
        }
    }

    /// What waits for the turn to begin.
    pub fn awaited(&self) -> Awaited {
        match self {
            Turn::Idle | Turn::Running { .. } => Awaited::default(),
            Turn::Reserved { stop } | Turn::Accepted { stop, .. } => Awaited { key: None, stop: *stop },
            Turn::Starting { key, stop } => Awaited {
                key: Some(key.clone()),
                stop: *stop,
            },
        }
    }

    /// What the server names the turn by, once it said so.
    pub fn id(&self) -> Option<&T> {
        match self {
            Turn::Accepted { turn, .. } | Turn::Running { turn } => Some(turn),
            Turn::Idle | Turn::Reserved { .. } | Turn::Starting { .. } => None,
        }
    }

    pub fn is_idle(&self) -> bool {
        matches!(self, Turn::Idle)
    }

    /// Whether no request for a turn is out and none runs, though a message may be read for one.
    pub fn rests(&self) -> bool {
        matches!(self, Turn::Idle | Turn::Reserved { .. })
    }

    pub fn is_running(&self) -> bool {
        matches!(self, Turn::Running { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn starting(key: &str) -> Turn<u8> {
        let mut turn = Turn::Idle;
        assert!(turn.start(key));
        turn
    }

    #[test]
    fn a_turn_goes_from_its_request_over_the_answer_to_its_end() {
        let mut turn = starting("m1");
        assert!(turn.id().is_none() && !turn.is_idle() && !turn.is_running());
        assert!(turn.answered("m1", 1));
        assert_eq!(turn.id(), Some(&1));
        assert!(!turn.is_running(), "an answer is not the beginning yet");
        turn.started(1);
        assert!(turn.is_running());
        assert_eq!(turn.ended(), Some(1));
        assert!(turn.is_idle());
    }

    #[test]
    fn only_one_message_starts_a_turn() {
        let mut turn: Turn<u8> = Turn::Idle;
        assert!(turn.reserve());
        assert!(!turn.reserve(), "a second message finds the turn taken");
        assert!(turn.start("m1"));
        assert!(!turn.start("m2") && !turn.reserve());
        assert_eq!(turn.awaited().key.as_deref(), Some("m1"));
        turn.answered("m1", 1);
        assert!(!turn.start("m2"));
        turn.started(1);
        assert!(!turn.start("m2"));
    }

    #[test]
    fn a_reservation_is_given_back_and_nothing_else_is() {
        let mut turn: Turn<u8> = Turn::Idle;
        turn.reserve();
        turn.release();
        assert!(turn.is_idle());
        let mut turn = starting("m1");
        turn.release();
        assert_eq!(turn, starting("m1"));
    }

    #[test]
    fn the_answer_may_come_after_the_beginning_or_the_end() {
        let mut turn = starting("m1");
        turn.started(1);
        assert!(!turn.answered("m1", 1) && !turn.refused("m1"));
        assert!(turn.is_running());
        turn.ended();
        assert!(!turn.answered("m1", 1), "a late answer brings no turn back");
        assert!(turn.is_idle());
        let mut next = starting("m2");
        assert!(
            !next.answered("m1", 1) && !next.refused("m1"),
            "it is another message's"
        );
        assert_eq!(next, starting("m2"));
    }

    #[test]
    fn a_refused_request_leaves_no_turn_and_no_stop() {
        let mut turn = starting("m1");
        turn.stop_once_begun();
        assert!(turn.refused("m1"));
        assert!(turn.is_idle());
        assert!(turn.start("m2"));
        assert!(!turn.awaited().stop, "the stop was for the turn before");
    }

    #[test]
    fn a_stop_before_the_beginning_is_kept_until_then() {
        let mut turn: Turn<u8> = Turn::Idle;
        turn.stop_once_begun();
        assert!(turn.is_idle(), "nothing to stop");
        turn.reserve();
        turn.stop_once_begun();
        turn.start("m1");
        assert!(turn.awaited().stop);
        turn.answered("m1", 1);
        assert_eq!(turn.awaited(), Awaited { key: None, stop: true });
        turn.started(1);
        assert_eq!(turn.awaited(), Awaited::default());
    }

    #[test]
    fn the_end_of_an_older_turn_leaves_a_waiting_one() {
        let mut turn = starting("m1");
        assert_eq!(turn.ended(), None);
        assert_eq!(turn, starting("m1"));
        turn.answered("m1", 1);
        assert_eq!(turn.ended(), Some(1), "a turn may end without a word of its beginning");
        assert!(turn.is_idle());
    }
}
