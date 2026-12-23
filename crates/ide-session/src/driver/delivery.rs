//! What became of each prompt, kept beside the feed so a client that missed a batch still learns it (E427).

use std::collections::VecDeque;

use ide_core::explain::Explained;
use ide_core::unknown::reads_unknown_as;
use serde::{Deserialize, Serialize};

use crate::feed::Signal;
use crate::id::TurnId;
use crate::turn::Outcome;

/// Where the prompt of a turn stands; what a newer version added reads as waiting, so the prompt does not go out again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum Delivery {
    /// It waits for the turn before it, for the session to take prompts or for its checkpoint.
    Waiting,
    /// It went out, with the agent's id of the message where the path gives one.
    Sent(Option<String>),
    /// The path refused it, in its words.
    Refused(String),
    /// It was dropped before it went out.
    Cancelled,
    /// The session knows no such turn, or no longer remembers it.
    Unknown,
}

reads_unknown_as!(Delivery, |_| Delivery::Waiting);

/// How many turns the driver remembers the delivery of.
const REMEMBERED: usize = 256;

/// The deliveries of the newest turns.
#[derive(Default)]
pub(super) struct Deliveries {
    recent: VecDeque<(TurnId, Delivery)>,
}

impl Deliveries {
    pub(super) fn waiting(&mut self, turn: TurnId) {
        if self.recent.len() >= REMEMBERED {
            self.recent.pop_front();
        }
        self.recent.push_back((turn, Delivery::Waiting));
    }

    /// Remembers `turn` with where its prompt stands already.
    pub(super) fn settled(&mut self, turn: TurnId, delivery: Delivery) {
        self.waiting(turn);
        self.set(turn, delivery);
    }

    /// Takes in what `signals` say about the prompts.
    pub(super) fn hear(&mut self, signals: &[Signal]) {
        for signal in signals {
            match signal {
                Signal::Delivered { turn, sent, .. } => {
                    let delivery = match sent {
                        Ok(id) => Delivery::Sent(id.clone()),
                        Err(Explained(why)) => Delivery::Refused(why.clone()),
                    };
                    self.set(*turn, delivery);
                }
                Signal::TurnEnded(end) if self.get(end.turn) == Delivery::Waiting => {
                    let delivery = match &end.outcome {
                        Outcome::Failed(why) => Delivery::Refused(why.clone()),
                        _ => Delivery::Cancelled,
                    };
                    self.set(end.turn, delivery);
                }
                _ => {}
            }
        }
    }

    pub(super) fn set(&mut self, turn: TurnId, delivery: Delivery) {
        if let Some((_, slot)) = self.recent.iter_mut().find(|(known, _)| *known == turn) {
            *slot = delivery;
        }
    }

    pub(super) fn get(&self, turn: TurnId) -> Delivery {
        (self.recent.iter())
            .find(|(known, _)| *known == turn)
            .map_or(Delivery::Unknown, |(_, delivery)| delivery.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::turn::TurnEnd;

    fn ended(turn: u64, outcome: Outcome) -> Signal {
        Signal::TurnEnded(TurnEnd {
            turn: TurnId(turn),
            outcome,
            #[cfg(feature = "checkpoints")]
            checkpoint: None,
            running_work: 0,
        })
    }

    #[test]
    fn each_prompt_keeps_where_it_stands_whether_or_not_a_signal_reached_anyone() {
        let mut deliveries = Deliveries::default();
        for turn in 1..=4 {
            deliveries.waiting(TurnId(turn));
        }
        deliveries.hear(&[
            Signal::Delivered {
                turn: TurnId(1),
                sent: Ok(Some("m1".into())),
                #[cfg(feature = "checkpoints")]
                checkpoint: None,
            },
            Signal::Delivered {
                turn: TurnId(2),
                sent: Err(Explained("no".into())),
                #[cfg(feature = "checkpoints")]
                checkpoint: None,
            },
            ended(1, Outcome::Cancelled),
            ended(3, Outcome::Cancelled),
        ]);
        assert_eq!(
            deliveries.get(TurnId(1)),
            Delivery::Sent(Some("m1".into())),
            "its end changes nothing"
        );
        assert_eq!(deliveries.get(TurnId(2)), Delivery::Refused("no".into()));
        assert_eq!(deliveries.get(TurnId(3)), Delivery::Cancelled);
        assert_eq!(deliveries.get(TurnId(4)), Delivery::Waiting);
        assert_eq!(deliveries.get(TurnId(9)), Delivery::Unknown);
    }

    #[test]
    fn only_the_newest_turns_are_remembered() {
        let mut deliveries = Deliveries::default();
        for turn in 1..=(REMEMBERED as u64 + 1) {
            deliveries.waiting(TurnId(turn));
        }
        assert_eq!(deliveries.get(TurnId(1)), Delivery::Unknown);
        assert_eq!(deliveries.get(TurnId(2)), Delivery::Waiting);
    }
}
