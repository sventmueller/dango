//! The prompts handed to the agent until it shows it took them (E474): filling the agent's input is no acceptance, so
//! a caller that keeps prompts on the disk lets go of one only as [`Driver::acceptance`](super::Driver::acceptance)
//! tells, and notes it as under way through the gate right before it goes.

use std::collections::VecDeque;
use std::time::SystemTime;

use ide_agent_core::Acceptance;
use ide_core::explain::Explained;
use ide_thread::{EntryKind, Thread, Update};

use super::Delivery;
use super::delivery::Deliveries;
use super::stopping::notice;
use crate::backend::Backend;
use crate::id::TurnId;
use crate::{PathKind, words};

/// Asked right before the prompt of a turn goes to the agent: whether it may, or why it has to wait.
pub type Gate = Box<dyn FnMut(TurnId) -> Result<(), Wait>>;

/// Why a [`Gate`] holds a prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wait {
    /// It is being noted, and whoever notes it has the session flushed once that is done.
    Noting,
    /// For these words, which the thread shows; it is tried again by itself.
    Told(Explained),
}

/// How many prompts the driver remembers as handed over.
const REMEMBERED: usize = 256;

pub(super) struct Handed {
    pub(super) turn: TurnId,
    /// What the agent's session knows it by; `None` on a path that gives no sign.
    pub(super) key: Option<String>,
    pub(super) at: SystemTime,
    /// Whether it began its turn rather than joining one.
    begins: bool,
    /// Whether its delivery still says that it waits.
    waits: bool,
    pub(super) stands: Acceptance,
}

#[derive(Default)]
pub(super) struct Handing {
    gate: Option<Gate>,
    handed: VecDeque<Handed>,
    /// The turn a notice tells the gate holds.
    held: Option<TurnId>,
}

impl Handing {
    pub(super) fn set_gate(&mut self, gate: Gate) {
        self.gate = Some(gate);
    }

    /// What the agent showed of the prompt of `turn`; `None` while it was not handed over, or is no longer remembered.
    pub(super) fn acceptance(&self, turn: TurnId) -> Option<Acceptance> {
        (self.handed.iter().rev())
            .find(|handed| handed.turn == turn)
            .map(|handed| handed.stands)
    }

    /// Whether the prompt of `turn` may go to the agent now; a notice in its thread tells why one has to wait.
    pub(super) fn may_go(&mut self, turn: TurnId, agent: &Backend) -> Result<(), Wait> {
        let Some(gate) = self.gate.as_mut() else {
            return Ok(());
        };
        let asked = gate(turn);
        match &asked {
            Ok(()) => self.let_go(turn, agent),
            Err(Wait::Told(Explained(why))) if self.held.replace(turn) != Some(turn) => {
                agent.tell(vec![notice(&gate_key(turn), why)]);
            }
            Err(Wait::Told(_) | Wait::Noting) => {}
        }
        asked
    }

    /// Takes back the notice that the gate holds the prompt of `turn`.
    pub(super) fn let_go(&mut self, turn: TurnId, agent: &Backend) {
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
    /// that [proves it](crate::PathTraits::proves_taking) only those it gives no sign of.
    pub(super) fn turn_over(&mut self, turn: TurnId, kind: PathKind) {
        if (self.handed.iter()).any(|handed| handed.turn == turn && handed.begins) {
            for handed in self.handed.iter_mut().filter(|handed| handed.turn <= turn) {
                let proven = kind.traits().proves_taking && handed.key.is_some();
                if handed.stands == Acceptance::Open && !proven {
                    handed.stands = Acceptance::Taken;
                }
            }
        }
    }

    /// The prompts of which a gone agent showed nothing, without the one that began the turn `ended`, which the user
    /// ended with it.
    pub(super) fn undecided(&self, ended: Option<TurnId>) -> impl Iterator<Item = &Handed> {
        (self.handed.iter()).filter(move |handed| handed.is_undecided() && !handed.began(ended))
    }

    /// Settles what a gone agent was handed: the prompt of the turn `ended` goes no more, and each of the others stands
    /// as `judged` says. One the agent provably did not take goes to `again`, which says what takes it out of the
    /// thread, or `None` where it cannot go again; what nobody can tell is told as unclear. The updates for the thread.
    pub(super) fn settle_gone(
        &mut self,
        ended: Option<TurnId>,
        judged: &[(TurnId, Acceptance)],
        deliveries: &mut Deliveries,
        mut again: impl FnMut(&Handed) -> Option<Update>,
    ) -> Vec<Update> {
        let mut updates = Vec::new();
        for mut handed in std::mem::take(&mut self.handed).into_iter().rev() {
            if handed.is_undecided() && handed.began(ended) {
                handed.stands = Acceptance::Refused;
            } else if handed.is_undecided() {
                let judged = judged.iter().find(|(turn, _)| *turn == handed.turn);
                handed.stands = judged.map_or(Acceptance::Unclear, |(_, stands)| *stands);
                if handed.stands == Acceptance::Absent
                    && let Some(update) = again(&handed)
                {
                    deliveries.set(handed.turn, Delivery::Waiting);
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
                    deliveries.set(handed.turn, delivery);
                }
            }
            self.handed.push_front(handed);
        }
        updates
    }
}

impl Handed {
    /// Whether the agent showed nothing of it, or that it does not have it.
    fn is_undecided(&self) -> bool {
        matches!(self.stands, Acceptance::Open | Acceptance::Absent)
    }

    fn began(&self, turn: Option<TurnId>) -> bool {
        self.begins && Some(self.turn) == turn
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
    pub(super) fn lost(&mut self, thread: &Thread) -> Vec<Update> {
        (std::mem::take(&mut self.0).into_iter())
            .filter(|(key, _)| thread.entry_by_key(key).is_none())
            .map(|(_, update)| update)
            .collect()
    }
}

fn gate_key(turn: TurnId) -> String {
    format!("gate-{}", turn.get())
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

    fn handed(turn: u64, begins: bool, stands: Acceptance) -> Handed {
        Handed {
            turn: TurnId(turn),
            key: Some(format!("k{turn}")),
            at: SystemTime::UNIX_EPOCH,
            begins,
            waits: !begins,
            stands,
        }
    }

    #[test]
    fn a_gone_agent_leaves_each_prompt_as_far_as_anyone_can_tell() {
        let mut handing = Handing::default();
        let mut deliveries = Deliveries::default();
        for turn in 1..=4 {
            deliveries.waiting(TurnId(turn));
            handing.handed.push_back(handed(turn, turn == 1, Acceptance::Open));
        }
        let ended = Some(TurnId(1));
        let undecided: Vec<TurnId> = handing.undecided(ended).map(|handed| handed.turn).collect();
        assert_eq!(
            undecided,
            [TurnId(2), TurnId(3), TurnId(4)],
            "the ended turn's goes no more"
        );
        let judged = [
            (TurnId(2), Acceptance::Taken),
            (TurnId(3), Acceptance::Absent),
            (TurnId(4), Acceptance::Unclear),
        ];
        let mut again = Vec::new();
        let updates = handing.settle_gone(ended, &judged, &mut deliveries, |handed| {
            again.push(handed.turn);
            Some(Update::Remove {
                key: handed.key.clone().unwrap_or_default(),
            })
        });
        assert_eq!(again, [TurnId(3)]);
        assert_eq!(updates.len(), 2, "one is told as unclear, one leaves the thread");
        assert_eq!(handing.acceptance(TurnId(1)), Some(Acceptance::Refused));
        assert_eq!(handing.acceptance(TurnId(2)), Some(Acceptance::Taken));
        assert_eq!(handing.acceptance(TurnId(3)), None, "it is handed over anew");
        assert_eq!(handing.acceptance(TurnId(4)), Some(Acceptance::Unclear));
        assert_eq!(deliveries.get(TurnId(2)), Delivery::Sent(None));
        assert_eq!(deliveries.get(TurnId(3)), Delivery::Waiting);
        assert!(matches!(deliveries.get(TurnId(4)), Delivery::Refused(_)));
    }
}
