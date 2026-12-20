//! The prompts handed to the agent until it shows it took them (E474): filling the agent's input is no acceptance, so
//! a caller that keeps prompts on the disk lets go of one only as [`Driver::acceptance`] tells, and notes it as under
//! way through the gate right before it goes.

use std::collections::VecDeque;
use std::time::SystemTime;

use ide_agent_core::Acceptance;
use ide_core::explain::Explained;
use ide_thread::{EntryKind, Thread, Update};

#[cfg(feature = "checkpoints")]
use super::checkpoints;
use super::delivery::Deliveries;
use super::stopping::notice;
use super::{Delivery, Driver, Phase, Prompt};
use crate::backend::Backend;
use crate::id::TurnId;
use crate::{PathKind, words};

/// Asked right before the prompt of a turn goes to the agent: whether it may, or the words for why it has to wait.
pub type Gate = Box<dyn FnMut(TurnId) -> Result<(), Explained>>;

/// How many prompts the driver remembers as handed over.
const REMEMBERED: usize = 256;

struct Handed {
    turn: TurnId,
    /// What the agent's session knows it by; `None` on a path that gives no sign.
    key: Option<String>,
    at: SystemTime,
    /// Whether it began its turn rather than joining one.
    begins: bool,
    /// Whether [`Driver::delivery`] still says that it waits.
    waits: bool,
    stands: Acceptance,
}

#[derive(Default)]
pub(super) struct Handing {
    gate: Option<Gate>,
    handed: VecDeque<Handed>,
    /// The turn a notice tells the gate holds.
    held: Option<TurnId>,
    pub(super) told: Told,
}

impl Handing {
    /// Whether the prompt of `turn` may go to the agent now; a notice in its thread tells why one has to wait.
    pub(super) fn may_go(&mut self, turn: TurnId, agent: &Backend) -> bool {
        let Some(gate) = self.gate.as_mut() else {
            return true;
        };
        match gate(turn) {
            Ok(()) => {
                self.let_go(turn, agent);
                true
            }
            Err(Explained(why)) => {
                if self.held.replace(turn) != Some(turn) {
                    agent.tell(vec![notice(&gate_key(turn), &why)]);
                }
                false
            }
        }
    }

    /// Takes back the notice that the gate holds the prompt of `turn`.
    fn let_go(&mut self, turn: TurnId, agent: &Backend) {
        if self.held.take_if(|held| *held == turn).is_some() {
            agent.tell(vec![Update::Remove { key: gate_key(turn) }]);
        }
    }

    /// Notes that the prompt of `turn` was handed to `agent` just now; `begins` and `waits` as [`Handed`] has them.
    pub(super) fn hand(&mut self, turn: TurnId, agent: &Backend, (begins, waits): (bool, bool)) {
        if self.handed.len() >= REMEMBERED {
            self.handed.pop_front();
        }
        self.handed.push_back(Handed {
            turn,
            key: agent.handed(),
            at: SystemTime::now(),
            begins,
            waits,
            stands: Acceptance::Open,
        });
    }

    /// Takes in what `agent` showed of the prompts handed to it.
    pub(super) fn settle(&mut self, agent: &Backend, deliveries: &mut Deliveries) {
        for handed in &mut self.handed {
            let Some(key) = &handed.key else { continue };
            if handed.stands == Acceptance::Open {
                handed.stands = agent.acceptance(key);
            }
            let open = handed.stands == Acceptance::Open;
            if !handed.waits || open && (agent.holds(key) || agent.is_ended()) {
                continue;
            }
            handed.waits = false;
            let delivery = match handed.stands {
                Acceptance::Open | Acceptance::Taken => Delivery::Sent(None),
                Acceptance::Unclear => Delivery::Refused(words::unclear_prompt().to_owned()),
                Acceptance::Refused | Acceptance::Absent => Delivery::Refused(words::refused_prompt().to_owned()),
            };
            deliveries.set(handed.turn, delivery);
        }
    }

    /// Counts the prompt of `turn`, whose turn the agent ended and runs on, as taken, and those before it; on a path
    /// that [proves it](PathKind::proves_taking) only those it gives no sign of.
    pub(super) fn turn_over(&mut self, turn: TurnId, kind: PathKind) {
        if (self.handed.iter()).any(|handed| handed.turn == turn && handed.begins) {
            for handed in self.handed.iter_mut().filter(|handed| handed.turn <= turn) {
                let proven = kind.proves_taking() && handed.key.is_some();
                if handed.stands == Acceptance::Open && !proven {
                    handed.stands = Acceptance::Taken;
                }
            }
        }
    }
}

impl Handed {
    /// What can be told of the prompt once `agent` is gone, which showed nothing of it: Claude Code's own record names
    /// the prompts it took.
    fn judged(&self, agent: &Driver) -> Acceptance {
        if self.stands == Acceptance::Absent {
            return Acceptance::Absent;
        }
        let (PathKind::Claude, Some(key), Some(session)) = (agent.kind, &self.key, agent.session_id()) else {
            return Acceptance::Unclear;
        };
        match crate::history::recorded(agent, session, key, self.at) {
            Some(true) => Acceptance::Taken,
            Some(false) => Acceptance::Absent,
            None => Acceptance::Unclear,
        }
    }
}

/// The notices told while no agent was ready: Codex, OpenCode and ACP agents replace the whole thread by their own
/// history as they open a conversation again.
#[derive(Default)]
pub(super) struct Told(Vec<(String, Update)>);

impl Told {
    pub(super) fn keep(&mut self, updates: &[Update]) {
        for update in updates {
            match update {
                Update::Put {
                    key: Some(key),
                    entry: EntryKind::Notice(_),
                    ..
                } => {
                    self.0.retain(|(kept, _)| kept != key);
                    self.0.push((key.clone(), update.clone()));
                }
                Update::Remove { key } => self.0.retain(|(kept, _)| kept != key),
                _ => {}
            }
        }
    }

    /// Forgets what it kept and returns what `thread` does not show.
    fn lost(&mut self, thread: &Thread) -> Vec<Update> {
        (std::mem::take(&mut self.0).into_iter())
            .filter(|(key, _)| thread.entry_by_key(key).is_none())
            .map(|(_, update)| update)
            .collect()
    }
}

fn gate_key(turn: TurnId) -> String {
    format!("gate-{}", turn.get())
}

impl Driver {
    /// Has `gate` asked before each prompt goes to the agent, at once or after it waited.
    pub fn gate_prompts(&mut self, gate: Gate) {
        self.handing.gate = Some(gate);
    }

    /// The turn the next prompt is known by, whichever call hands it over.
    pub fn upcoming_turn(&self) -> TurnId {
        TurnId(self.next_turn + 1)
    }

    /// What the agent showed of the prompt of `turn`; `None` while it was not handed over, or is no longer remembered.
    pub fn acceptance(&self, turn: TurnId) -> Option<Acceptance> {
        (self.handing.handed.iter().rev())
            .find(|handed| handed.turn == turn)
            .map(|handed| handed.stands)
    }

    /// A new id for a prompt, for [`ide_thread::UserMessage::go_as`], on a path whose agent keeps it in its record.
    pub fn prompt_id(&self) -> Option<String> {
        self.backend.prompt_id()
    }

    /// Lays `updates` of the app's own into the thread, such as a notice, which stays when the agent opens the
    /// conversation again.
    pub fn tell(&mut self, updates: Vec<Update>) {
        if !self.ready {
            self.handing.told.keep(&updates);
        }
        self.backend.tell(updates);
        self.inbox.poke();
    }

    /// Lays the notices told before the agent was ready into the thread again where its history replaced them.
    pub(super) fn tell_lost(&mut self) {
        let lost = self.handing.told.lost(&self.backend.snapshot());
        if !lost.is_empty() {
            self.backend.tell(lost);
            self.inbox.poke();
        }
    }

    /// Settles what the agent the user ended was handed, once its process is gone: the prompt of the turn the user
    /// ended goes no more; of the others, what the agent provably did not take goes before the prompts that wait, and
    /// what nobody can tell is told as unclear. The updates for the thread.
    pub(super) fn settle_gone(&mut self) -> Vec<Update> {
        self.handing.settle(&self.backend, &mut self.deliveries);
        let ended = self.turn();
        let mut updates = Vec::new();
        for mut handed in std::mem::take(&mut self.handing.handed).into_iter().rev() {
            let open = matches!(handed.stands, Acceptance::Open | Acceptance::Absent);
            if open && handed.begins && Some(handed.turn) == ended {
                handed.stands = Acceptance::Refused;
            } else if open {
                handed.stands = handed.judged(self);
                let again = (handed.stands == Acceptance::Absent)
                    .then(|| self.take_back(&handed))
                    .flatten();
                if let Some(update) = again {
                    updates.push(update);
                    continue;
                }
                let delivery = if handed.stands == Acceptance::Taken {
                    Delivery::Sent(None)
                } else {
                    handed.stands = Acceptance::Unclear;
                    let key = format!("unclear-{}", handed.turn.get());
                    updates.push(notice(&key, words::unclear_prompt()));
                    Delivery::Refused(words::unclear_prompt().to_owned())
                };
                if std::mem::take(&mut handed.waits) {
                    self.deliveries.set(handed.turn, delivery);
                }
            }
            self.handing.handed.push_front(handed);
        }
        updates
    }

    /// Puts the message of `handed` before the prompts that wait; the update that takes it out of the thread, which
    /// shows it again as it goes out.
    fn take_back(&mut self, handed: &Handed) -> Option<Update> {
        let id = handed.key.as_deref()?;
        let thread = self.backend.snapshot();
        let (key, mut message) = [id.to_owned(), format!("user:{id}")].into_iter().find_map(|key| {
            let message = match &thread.entry_by_key(&key)?.kind {
                EntryKind::UserMessage(message) => message.clone(),
                _ => return None,
            };
            Some((key, message))
        })?;
        if self.backend.prompt_id().is_some() {
            message.go_as(id);
        }
        let prompt = Prompt {
            message,
            ..Prompt::default()
        };
        self.queue.push_front((handed.turn, prompt));
        self.deliveries.set(handed.turn, Delivery::Waiting);
        Some(Update::Remove { key })
    }

    /// Takes the prompt of `turn` back while it did not go to the agent yet, as one whose caller could not keep it;
    /// its delivery then reads cancelled, and no signal tells of it, since the caller hears of it through its own
    /// answer.
    pub fn withdraw(&mut self, turn: TurnId) -> Option<Prompt> {
        let prompt = if let Some(at) = self.queue.iter().position(|(waiting, _)| *waiting == turn) {
            self.queue.remove(at)?.1
        } else {
            let open = (self.open).take_if(|open| open.turn == turn && !matches!(open.phase, Phase::Running))?;
            #[cfg(feature = "checkpoints")]
            checkpoints::finish(self, &open);
            self.inbox.poke();
            match open.phase {
                Phase::Checkpointing(prompt) | Phase::Retrying(prompt) => prompt,
                Phase::Running => return None,
            }
        };
        self.handing.let_go(turn, &self.backend);
        self.deliveries.set(turn, Delivery::Cancelled);
        Some(prompt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_a_turn_is_no_sign_where_the_session_gives_its_own() {
        let after = |kind: PathKind, key: Option<&str>| {
            let mut handing = Handing::default();
            handing.handed.push_back(Handed {
                turn: TurnId(1),
                key: key.map(str::to_owned),
                at: SystemTime::UNIX_EPOCH,
                begins: true,
                waits: false,
                stands: Acceptance::Open,
            });
            handing.turn_over(TurnId(1), kind);
            handing.handed[0].stands
        };
        assert_eq!(after(PathKind::Claude, Some("k")), Acceptance::Taken);
        assert_eq!(after(PathKind::Codex, Some("k")), Acceptance::Open);
        assert_eq!(
            after(PathKind::Codex, None),
            Acceptance::Taken,
            "nothing else will tell"
        );
        #[cfg(feature = "own-agent")]
        assert_eq!(after(PathKind::Own, Some("k")), Acceptance::Open);
    }
}
