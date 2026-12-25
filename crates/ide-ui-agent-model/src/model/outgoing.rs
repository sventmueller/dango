//! The prompt on its way from the tab to its session, until it went out.

use ide_session::TurnId;
use ide_thread::UserMessage;

/// Where the prompt on its way stands.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) enum Outgoing {
    #[default]
    Nothing,
    /// A prompt goes to the session, which has not answered yet.
    Sending,
    /// The session's driver holds a message until its checkpoint is taken and it goes out.
    Held {
        held: Box<Held>,
        /// Whether the tab is still sending, so later messages wait; one sent again under its id holds up none.
        sending: bool,
    },
}

/// The message the driver holds, with the turn it begins and the id it went under.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Held {
    pub(super) turn: TurnId,
    pub(super) message: UserMessage,
    pub(super) once: String,
}

impl Outgoing {
    /// The tab sends a prompt.
    pub(super) fn begin(&mut self) {
        match self {
            Outgoing::Nothing | Outgoing::Sending => *self = Outgoing::Sending,
            Outgoing::Held { sending, .. } => *sending = true,
        }
    }

    /// The driver took `held`, in place of one it held before.
    pub(super) fn hold(&mut self, held: Held) {
        let sending = self.is_sending();
        *self = Outgoing::Held {
            held: Box::new(held),
            sending,
        };
    }

    /// The tab's sending is over; a message the driver holds stays until its turn is heard of.
    pub(super) fn settle(&mut self) {
        match self {
            Outgoing::Nothing | Outgoing::Sending => *self = Outgoing::Nothing,
            Outgoing::Held { sending, .. } => *sending = false,
        }
    }

    /// Takes the message that begins `turn`; one of another turn stays.
    pub(super) fn take(&mut self, turn: TurnId) -> Option<Held> {
        match std::mem::take(self) {
            Outgoing::Held { held, sending } if held.turn == turn => {
                if sending {
                    *self = Outgoing::Sending;
                }
                Some(*held)
            }
            other => {
                *self = other;
                None
            }
        }
    }

    /// Takes the message the driver holds, whose session is over, and with it the sending.
    pub(super) fn take_back(&mut self) -> Option<Held> {
        match std::mem::take(self) {
            Outgoing::Held { held, .. } => Some(*held),
            other => {
                *self = other;
                None
            }
        }
    }

    pub(super) fn held(&self) -> Option<&Held> {
        match self {
            Outgoing::Nothing | Outgoing::Sending => None,
            Outgoing::Held { held, .. } => Some(held),
        }
    }

    pub(super) fn is_sending(&self) -> bool {
        match self {
            Outgoing::Nothing => false,
            Outgoing::Sending => true,
            Outgoing::Held { sending, .. } => *sending,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(turn: u64) -> Held {
        Held {
            turn: serde_json::from_str(&turn.to_string()).expect("a turn"),
            message: UserMessage::default(),
            once: format!("c{turn}"),
        }
    }

    #[test]
    fn a_prompt_holds_up_the_next_from_its_sending_until_it_went_out() {
        let mut outgoing = Outgoing::default();
        outgoing.begin();
        assert!(outgoing.is_sending() && outgoing.held().is_none());
        outgoing.hold(held(1));
        assert!(outgoing.is_sending());
        assert_eq!(outgoing.take(held(2).turn), None, "another turn's news");
        assert_eq!(outgoing.take(held(1).turn), Some(held(1)));
        assert_eq!(outgoing, Outgoing::Sending, "until it is delivered");
        outgoing.settle();
        assert_eq!(outgoing, Outgoing::Nothing);
    }

    #[test]
    fn a_prompt_sent_again_holds_up_none() {
        let mut outgoing = Outgoing::default();
        outgoing.hold(held(1));
        assert!(!outgoing.is_sending());
        outgoing.begin();
        assert!(outgoing.is_sending() && outgoing.held() == Some(&held(1)));
        outgoing.settle();
        assert!(!outgoing.is_sending() && outgoing.held() == Some(&held(1)));
        assert_eq!(outgoing.take(held(1).turn), Some(held(1)));
        assert_eq!(outgoing, Outgoing::Nothing);
    }

    #[test]
    fn the_end_of_the_session_takes_back_only_what_its_driver_held() {
        let mut outgoing = Outgoing::default();
        outgoing.begin();
        assert_eq!(outgoing.take_back(), None);
        assert!(outgoing.is_sending(), "its answer is still to come");
        outgoing.hold(held(1));
        assert_eq!(outgoing.take_back(), Some(held(1)));
        assert_eq!(outgoing, Outgoing::Nothing);
    }
}
