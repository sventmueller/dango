//! The prompts on their way to the agent: each gets the number of its turn, waits in order and within bounds (E435),
//! passes the gate, and is followed until the agent shows what it made of it.

use std::collections::VecDeque;

use ide_agent_core::{Acceptance, Joined};
use ide_thread::{EntryKind, Update};

use super::delivery::Deliveries;
use super::handover::{Gate, Handed, Handing};
use super::{Delivery, Prompt, SendError};
use crate::PathKind;
use crate::backend::Backend;
use crate::feed::Signal;
use crate::id::TurnId;

/// How many prompts may wait at once.
const MAX_QUEUED: usize = 64;

/// How many bytes the prompts that wait may hold together; a single larger one is still taken into an empty queue.
const MAX_QUEUED_BYTES: usize = 64 << 20;

#[derive(Default)]
pub(super) struct Outgoing {
    waiting: VecDeque<(TurnId, Prompt)>,
    /// The number of the newest turn.
    newest: u64,
    deliveries: Deliveries,
    /// The prompts handed to the agent, until it shows that it took them.
    handing: Handing,
    /// The turn of the last message that was steered.
    steered: Option<TurnId>,
}

impl Outgoing {
    /// The turn the next prompt is known by, whichever call hands it over.
    pub(super) fn upcoming(&self) -> TurnId {
        TurnId(self.newest + 1)
    }

    fn number(&mut self) -> TurnId {
        self.newest += 1;
        TurnId(self.newest)
    }

    /// Lets `prompt` wait behind the others where it finds room.
    pub(super) fn enqueue(&mut self, prompt: Prompt) -> Result<TurnId, SendError> {
        if !has_room(&self.waiting, &prompt) {
            return Err(SendError::Full);
        }
        let turn = self.number();
        self.deliveries.waiting(turn);
        self.waiting.push_back((turn, prompt));
        Ok(turn)
    }

    pub(super) fn len(&self) -> usize {
        self.waiting.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// Takes the prompt that waits longest.
    pub(super) fn next(&mut self) -> Option<(TurnId, Prompt)> {
        self.waiting.pop_front()
    }

    /// Drops the prompts that wait; their turns.
    pub(super) fn clear(&mut self) -> Vec<TurnId> {
        self.waiting.drain(..).map(|(turn, _)| turn).collect()
    }

    pub(super) fn set_gate(&mut self, gate: Gate) {
        self.handing.set_gate(gate);
    }

    /// Whether the prompt of `turn` may go to `agent` now.
    pub(super) fn may_go(&mut self, turn: TurnId, agent: &Backend) -> bool {
        self.handing.may_go(turn, agent)
    }

    /// Notes that the prompt of `turn` went to `agent` and begins its turn.
    pub(super) fn sent(&mut self, turn: TurnId, agent: &Backend) {
        self.handing.hand(turn, agent, (true, false));
    }

    /// Notes a prompt that went into the running turn of `agent` as `joined` tells; the turn it is known by.
    pub(super) fn joined(&mut self, joined: Joined, agent: &Backend) -> TurnId {
        let turn = self.number();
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
        self.handing.hand(turn, agent, (false, waits));
        turn
    }

    pub(super) fn steered(&self) -> Option<TurnId> {
        self.steered
    }

    /// The last message that was steered is known by `turn`, or went nowhere.
    pub(super) fn set_steered(&mut self, turn: Option<TurnId>) {
        self.steered = turn;
    }

    /// Takes in what `agent` showed of the prompts handed to it.
    pub(super) fn settle(&mut self, agent: &Backend) {
        self.handing.settle(agent, &mut self.deliveries);
    }

    /// The agent of a session of `kind` ended `turn` and runs on.
    pub(super) fn turn_over(&mut self, turn: TurnId, kind: PathKind) {
        self.handing.turn_over(turn, kind);
    }

    /// Takes in what `signals` say about the prompts.
    pub(super) fn hear(&mut self, signals: &[Signal]) {
        self.deliveries.hear(signals);
    }

    pub(super) fn delivery(&self, turn: TurnId) -> Delivery {
        self.deliveries.get(turn)
    }

    pub(super) fn acceptance(&self, turn: TurnId) -> Option<Acceptance> {
        self.handing.acceptance(turn)
    }

    /// The prompts a gone agent showed nothing of, without the one of the turn `ended`.
    pub(super) fn undecided(&self, ended: Option<TurnId>) -> impl Iterator<Item = &Handed> {
        self.handing.undecided(ended)
    }

    /// Settles what the gone `agent` was handed as [`Handing::settle_gone`] does; what it did not take goes before the
    /// prompts that wait.
    pub(super) fn settle_gone(
        &mut self,
        ended: Option<TurnId>,
        judged: &[(TurnId, Acceptance)],
        agent: &Backend,
    ) -> Vec<Update> {
        let waiting = &mut self.waiting;
        (self.handing).settle_gone(ended, judged, &mut self.deliveries, |handed| {
            let (prompt, update) = taken_back(handed, agent)?;
            waiting.push_front((handed.turn, prompt));
            Some(update)
        })
    }

    /// Takes the prompt of `turn` out of those that wait.
    pub(super) fn withdraw(&mut self, turn: TurnId) -> Option<Prompt> {
        let at = self.waiting.iter().position(|(waiting, _)| *waiting == turn)?;
        self.waiting.remove(at).map(|(_, prompt)| prompt)
    }

    /// Notes that the prompt of `turn` was withdrawn before it went to `agent`.
    pub(super) fn withdrawn(&mut self, turn: TurnId, agent: &Backend) {
        self.handing.let_go(turn, agent);
        self.deliveries.set(turn, Delivery::Cancelled);
    }
}

/// The message of `handed` as a prompt to go again, and the update that takes it out of the thread of `agent`, which
/// shows it again as it goes out.
fn taken_back(handed: &Handed, agent: &Backend) -> Option<(Prompt, Update)> {
    let id = handed.key.as_deref()?;
    let thread = agent.snapshot();
    let (key, mut message) = [id.to_owned(), format!("user:{id}")].into_iter().find_map(|key| {
        let message = match &thread.entry_by_key(&key)?.kind {
            EntryKind::UserMessage(message) => message.clone(),
            _ => return None,
        };
        Some((key, message))
    })?;
    if agent.prompt_id().is_some() {
        message.go_as(id);
    }
    let prompt = Prompt {
        message,
        ..Prompt::default()
    };
    Some((prompt, Update::Remove { key }))
}

/// The bytes `prompt` holds, as far as they weigh.
fn weight(prompt: &Prompt) -> usize {
    let attachments = serde_json::to_vec(&prompt.message.attachments).map_or(0, |bytes| bytes.len());
    #[cfg(feature = "checkpoints")]
    let buffers: usize = prompt.buffers.iter().map(|(_, bytes)| bytes.len()).sum();
    #[cfg(not(feature = "checkpoints"))]
    let buffers = 0;
    prompt.message.text.len() + attachments + buffers
}

/// Whether `prompt` finds room behind those that wait in `queue`.
pub(super) fn has_room(queue: &VecDeque<(TurnId, Prompt)>, prompt: &Prompt) -> bool {
    if queue.is_empty() {
        return true;
    }
    let waiting: usize = queue.iter().map(|(_, waiting)| weight(waiting)).sum();
    queue.len() < MAX_QUEUED && waiting + weight(prompt) <= MAX_QUEUED_BYTES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prompt_weighs_its_text_and_attachments() {
        let prompt = Prompt::new("four");
        assert_eq!(weight(&prompt), 4 + "[]".len());
    }

    #[test]
    fn prompts_go_in_the_order_they_came_and_each_has_a_turn_of_its_own() {
        let mut outgoing = Outgoing::default();
        assert_eq!(outgoing.upcoming(), TurnId(1));
        for text in ["one", "two", "three"] {
            outgoing.enqueue(Prompt::new(text)).unwrap();
        }
        assert_eq!(outgoing.withdraw(TurnId(2)), Some(Prompt::new("two")));
        assert_eq!(outgoing.withdraw(TurnId(2)), None);
        assert_eq!(outgoing.next(), Some((TurnId(1), Prompt::new("one"))));
        assert_eq!(outgoing.clear(), [TurnId(3)]);
        assert!(outgoing.is_empty());
        assert_eq!(outgoing.upcoming(), TurnId(4), "no number comes twice");
    }

    #[test]
    fn a_full_queue_refuses_a_prompt_without_a_number_for_it() {
        let mut outgoing = Outgoing::default();
        for _ in 0..MAX_QUEUED {
            outgoing.enqueue(Prompt::new("x")).unwrap();
        }
        let upcoming = outgoing.upcoming();
        assert_eq!(outgoing.enqueue(Prompt::new("x")), Err(SendError::Full));
        assert_eq!((outgoing.upcoming(), outgoing.len()), (upcoming, MAX_QUEUED));
        assert_eq!(outgoing.delivery(upcoming), Delivery::Unknown);
    }
}
