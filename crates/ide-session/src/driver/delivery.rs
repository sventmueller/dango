//! What became of each prompt, kept beside the feed so a client that missed a batch still learns it (E427), and the
//! bounds of the prompts that wait (E435).

use std::collections::VecDeque;

use ide_agent_core::Joined;
use ide_core::explain::Explained;
use ide_core::unknown::reads_unknown_as;
use serde::{Deserialize, Serialize};

use super::{Driver, Prompt};
use crate::command::Marked;
use crate::feed::Signal;
use crate::id::{SubscriberId, TurnId};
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

/// How many prompts may wait at once.
pub(crate) const MAX_QUEUED: usize = 64;

/// How many bytes the prompts that wait may hold together; a single larger one is still taken into an empty queue.
pub(crate) const MAX_QUEUED_BYTES: usize = 64 << 20;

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

/// The bytes `prompt` holds, as far as they weigh.
pub(super) fn weight(prompt: &Prompt) -> usize {
    let attachments = serde_json::to_vec(&prompt.message.attachments).map_or(0, |bytes| bytes.len());
    #[cfg(feature = "checkpoints")]
    let buffers: usize = prompt.buffers.iter().map(|(_, bytes)| bytes.len()).sum();
    #[cfg(not(feature = "checkpoints"))]
    let buffers = 0;
    prompt.message.text.len() + attachments + buffers
}

impl Driver {
    /// Where the prompt of `turn` stands.
    pub fn delivery(&self, turn: TurnId) -> Delivery {
        self.deliveries.get(turn)
    }

    /// Notes a prompt that went into the running turn as `joined` tells; the turn it is known by.
    pub(super) fn joined(&mut self, joined: Joined) -> TurnId {
        self.next_turn += 1;
        let turn = TurnId(self.next_turn);
        let waits = match joined {
            Joined::Taken(id) => {
                self.deliveries.settled(turn, Delivery::Sent(id));
                false
            }
            Joined::Held(_) => {
                self.deliveries.waiting(turn);
                true
            }
        };
        self.handing.hand(turn, &self.backend, (false, waits));
        turn
    }

    /// The turn the message the last [`Driver::steer`] sent is known by.
    pub fn steered(&self) -> Option<TurnId> {
        self.steered
    }

    /// Changes with every start of the driver, also of a released session that starts again.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The subscriber taken under `key`, made now unless it is there; a repeated key starts its feed again from the
    /// snapshot instead of adding a second subscriber (E428).
    pub(crate) fn subscribe_as(&mut self, key: &str) -> SubscriberId {
        self.feeds.subscribe_as(key)
    }

    /// What waits for `subscriber`, emptied, for a copy in another process, with only the additions to the texts that
    /// copy holds (E462); the `whole` thread for a copy that missed a batch. `None` for one that unsubscribed.
    pub(crate) fn take_grown(&mut self, subscriber: SubscriberId, whole: bool) -> Option<Marked> {
        let thread = self.shared_thread();
        self.feeds.take_grown(subscriber, whole, &thread)
    }

    /// Hands `changes` and `signals` to the subscribers, noting what they say about the prompts first.
    pub(crate) fn publish(&mut self, changes: &[ide_thread::Change], signals: &[Signal]) -> Vec<SubscriberId> {
        self.deliveries.hear(signals);
        self.feeds.publish(changes, signals)
    }
}

/// Whether `prompt` finds room behind those that wait in `queue`.
pub(super) fn has_room(queue: &VecDeque<(TurnId, Prompt)>, prompt: &Prompt) -> bool {
    if queue.is_empty() {
        return true;
    }
    let waiting: usize = queue.iter().map(|(_, waiting)| weight(waiting)).sum();
    queue.len() < MAX_QUEUED && waiting + weight(prompt) <= MAX_QUEUED_BYTES
}

/// A number that differs for every driver started, also across restarts of the process; in microseconds, as nanoseconds
/// do not fit the whole numbers a JavaScript client reads.
pub(super) fn new_generation() -> u64 {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since.as_micros()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::turn::TurnEnd;

    #[test]
    fn a_generation_is_a_number_every_client_reads_exactly() {
        let generation = new_generation();
        assert!(generation > 1_700_000_000_000_000 && generation < ide_core::json::LARGEST_NUMBER);
    }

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

    #[test]
    fn a_prompt_weighs_its_text_and_attachments() {
        let prompt = Prompt::new("four");
        assert_eq!(weight(&prompt), 4 + "[]".len());
    }
}
