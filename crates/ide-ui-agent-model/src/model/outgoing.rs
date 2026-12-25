//! The prompts on their way from the tab to its session, until they went out.

use ide_session::TurnId;
use ide_thread::UserMessage;

/// Where the prompts on their way stand.
#[derive(Debug, Default)]
pub(super) struct Outgoing {
    /// A prompt goes to the session, which has not answered yet.
    asking: bool,
    /// What the session's driver holds until its checkpoint is taken and it goes out, oldest first.
    held: Vec<Held>,
}

/// A message the driver holds, with the turn it begins and the id it went under.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Held {
    pub(super) turn: TurnId,
    pub(super) message: UserMessage,
    pub(super) once: String,
    /// Whether later messages wait for it; one sent again under its id holds up none.
    pub(super) blocks: bool,
}

impl Outgoing {
    /// The tab sends a prompt.
    pub(super) fn begin(&mut self) {
        self.asking = true;
    }

    /// The driver took `held`, which answers the prompt the tab sent where that one blocks.
    pub(super) fn hold(&mut self, held: Held) {
        if held.blocks {
            self.asking = false;
        }
        self.held.push(held);
    }

    /// The prompt the tab sent went out, was refused or is back; what the driver holds stays until its turn is heard of.
    pub(super) fn settle(&mut self) {
        self.asking = false;
    }

    /// Takes the message that begins `turn`; those of other turns stay.
    pub(super) fn take(&mut self, turn: TurnId) -> Option<Held> {
        let at = self.held.iter().position(|held| held.turn == turn)?;
        Some(self.held.remove(at))
    }

    /// Takes the messages the driver holds, whose session is over.
    pub(super) fn take_back(&mut self) -> Vec<Held> {
        std::mem::take(&mut self.held)
    }

    pub(super) fn held(&self) -> &[Held] {
        &self.held
    }

    pub(super) fn is_sending(&self) -> bool {
        self.asking || self.held.iter().any(|held| held.blocks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(turn: u64, blocks: bool) -> Held {
        Held {
            turn: serde_json::from_str(&turn.to_string()).expect("a turn"),
            message: UserMessage::default(),
            once: format!("c{turn}"),
            blocks,
        }
    }

    #[test]
    fn a_prompt_holds_up_the_next_from_its_sending_until_it_went_out() {
        let mut outgoing = Outgoing::default();
        outgoing.begin();
        assert!(outgoing.is_sending() && outgoing.held().is_empty());
        outgoing.hold(held(1, true));
        assert!(outgoing.is_sending());
        assert_eq!(outgoing.take(held(2, true).turn), None, "another turn's news");
        assert_eq!(outgoing.take(held(1, true).turn), Some(held(1, true)));
        assert!(!outgoing.is_sending());
    }

    #[test]
    fn prompts_sent_again_are_all_held_and_hold_up_none() {
        let mut outgoing = Outgoing::default();
        outgoing.hold(held(1, false));
        outgoing.hold(held(2, false));
        assert!(!outgoing.is_sending());
        outgoing.begin();
        assert_eq!(outgoing.take(held(1, false).turn), Some(held(1, false)));
        assert!(outgoing.is_sending(), "the new prompt still waits for its answer");
        outgoing.hold(held(3, true));
        assert_eq!(outgoing.take(held(2, false).turn), Some(held(2, false)));
        assert!(outgoing.is_sending(), "the new prompt is still held");
        assert_eq!(outgoing.take(held(3, true).turn), Some(held(3, true)));
        assert!(!outgoing.is_sending());
    }

    #[test]
    fn the_end_of_the_session_takes_back_all_its_driver_held_in_their_order() {
        let mut outgoing = Outgoing::default();
        outgoing.begin();
        assert!(outgoing.take_back().is_empty());
        assert!(outgoing.is_sending(), "its answer is still to come");
        outgoing.hold(held(1, true));
        outgoing.hold(held(2, false));
        assert_eq!(outgoing.take_back(), [held(1, true), held(2, false)]);
        assert!(!outgoing.is_sending());
    }
}
