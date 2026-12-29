//! What the iPhone's deliverer decides (E414, E421): which prompts of the outbox go now, at most a few at a time and
//! one per thread in the order they were sent, what an answer means for a prompt, and when the prompts that rest after
//! a failure go again. Sending, timers and the outbox's file stay with the app.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use crate::Outcome;
use crate::outbox::{Entry, Note, backoff};

/// How many prompts are on their way at once.
pub const PARALLEL: usize = 3;

/// Why a command did not get through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The Mac or server said no, with its reason; the same command would be refused again.
    Refused(String),
    /// It was not stored or not answered in time; the Mac may still carry it out, so it goes again under its id.
    Lost(String),
    /// The Mac took it but cannot say whether it took effect, for the reason given; it goes again only under its id.
    Unclear(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.reason())
    }
}

impl Failure {
    /// Why, in the user's words.
    pub fn reason(&self) -> &str {
        match self {
            Failure::Refused(why) | Failure::Lost(why) | Failure::Unclear(why) => why,
        }
    }

    pub fn into_reason(self) -> String {
        match self {
            Failure::Refused(why) | Failure::Lost(why) | Failure::Unclear(why) => why,
        }
    }

    /// The failure an answer of `outcome` means, where the Mac marked a refusal `unclear`.
    pub fn of(outcome: Outcome, unclear: bool) -> Option<Failure> {
        match outcome {
            Outcome::Done => None,
            Outcome::Refused(why) if unclear => Some(Failure::Unclear(why)),
            Outcome::Refused(why) => Some(Failure::Refused(why)),
        }
    }
}

/// What the Mac answered to a prompt the deliverer sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delivery {
    /// It goes again under its id, as the deliverer tries once more.
    Sending,
    Delivered,
    Refused(String),
    Unclear,
    Lost(String),
}

impl Delivery {
    pub fn of(answer: Result<(), Failure>) -> Delivery {
        match answer {
            Ok(()) => Delivery::Delivered,
            Err(Failure::Refused(why)) => Delivery::Refused(why),
            Err(Failure::Unclear(_)) => Delivery::Unclear,
            Err(Failure::Lost(why)) => Delivery::Lost(why),
        }
    }

    /// What the outbox notes of the prompt; a delivered one leaves it instead.
    pub fn note(&self) -> Option<Note> {
        match self {
            Delivery::Refused(why) => Some(Note::Refused(why.clone())),
            Delivery::Unclear => Some(Note::Unclear),
            _ => None,
        }
    }

    /// Whether the outbox lets the prompt go: only the server's `Done`, which it answers once it owns the prompt for
    /// good; an unclear or lost answer keeps it to go again under its id.
    pub fn settles(&self) -> bool {
        *self == Delivery::Delivered
    }

    /// Whether the prompt rests until the next try.
    fn rests(&self) -> bool {
        matches!(self, Delivery::Unclear | Delivery::Lost(_))
    }
}

/// A rest after a failure: it ends after `wait` unless a later failure or a kick came first, which [`Deliverer::rested`]
/// tells by `timer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rest {
    pub timer: u64,
    pub wait: Duration,
}

#[derive(Debug, Default)]
pub struct Deliverer {
    /// The commands on their way, with the threads or workspaces they go to.
    sending: HashMap<String, String>,
    /// The commands that wait for the next try after a failure, and the threads behind them.
    resting: HashSet<String>,
    /// The failures in a row, which space the tries.
    failures: u32,
    /// Counts the rests begun and the kicks, so only the latest rest ends.
    timer: u64,
}

impl Deliverer {
    /// Something says the Mac may be reachable again: whatever rests goes at the next pick.
    pub fn kick(&mut self) {
        self.resting.clear();
        self.failures = 0;
        self.timer += 1;
    }

    /// The user asked to send prompt `id` again under its id.
    pub fn again(&mut self, id: &str) {
        self.resting.remove(id);
    }

    /// The first command of each thread or workspace of `queues`, as [`crate::outbox::Outbox::queues`] gives them,
    /// that goes now: while fewer than [`PARALLEL`] are on their way and none to the same one is; they count as on
    /// their way from now.
    pub fn pick(&mut self, queues: Vec<Vec<Entry>>) -> Vec<Entry> {
        let mut going = Vec::new();
        for queue in queues {
            if self.sending.len() >= PARALLEL {
                break;
            }
            let Some(first) = queue.into_iter().next() else {
                continue;
            };
            let target = first.target().to_owned();
            if self.sending.values().any(|busy| *busy == target) || self.resting.contains(&first.command.id) {
                continue;
            }
            self.sending.insert(first.command.id.clone(), target);
            going.push(first);
        }
        going
    }

    /// Notes `delivery`, the answer to prompt `id`; the rest that follows a failure, which the app ends after its wait
    /// with [`Deliverer::rested`].
    pub fn answered(&mut self, id: &str, delivery: &Delivery) -> Option<Rest> {
        self.sending.remove(id);
        if !delivery.rests() {
            self.failures = 0;
            return None;
        }
        self.resting.insert(id.to_owned());
        self.failures = self.failures.saturating_add(1);
        self.timer += 1;
        Some(Rest {
            timer: self.timer,
            wait: backoff(self.failures.saturating_sub(1)),
        })
    }

    /// The wait of rest `timer` ended: whether it was the latest, in which case what rests goes at the next pick.
    pub fn rested(&mut self, timer: u64) -> bool {
        let current = self.timer == timer;
        if current {
            self.resting.clear();
        }
        current
    }

    pub fn is_sending(&self, id: &str) -> bool {
        self.sending.contains_key(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Command};

    fn entry(id: &str, session: &str, sent: f64) -> Entry {
        Entry {
            command: Command {
                id: id.into(),
                sent,
                action: Action::Prompt {
                    session: session.into(),
                    text: id.into(),
                    images: Vec::new(),
                },
                spoken: false,
            },
            images: Vec::new(),
            known: None,
            note: None,
            unclear: 0,
            tab: None,
            seen: false,
            workspace: None,
            agent: None,
        }
    }

    fn ids(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|entry| entry.command.id.as_str()).collect()
    }

    #[test]
    fn one_prompt_per_thread_goes_and_no_more_than_a_few_at_once() {
        let mut deliverer = Deliverer::default();
        let queues = vec![
            vec![entry("a1", "a", 1.0), entry("a2", "a", 2.0)],
            vec![entry("b1", "b", 3.0)],
            vec![entry("c1", "c", 4.0)],
            vec![entry("d1", "d", 5.0)],
        ];
        assert_eq!(ids(&deliverer.pick(queues.clone())), ["a1", "b1", "c1"]);
        assert!(
            deliverer.pick(queues).is_empty(),
            "the threads are busy and the slots taken"
        );
        assert_eq!(deliverer.answered("a1", &Delivery::Delivered), None);
        let next = vec![vec![entry("a2", "a", 2.0)], vec![entry("d1", "d", 5.0)]];
        assert_eq!(ids(&deliverer.pick(next)), ["a2"]);
    }

    #[test]
    fn a_failure_rests_its_prompt_with_a_growing_wait_until_the_latest_rest_ends_or_a_kick() {
        let mut deliverer = Deliverer::default();
        let queue = || vec![vec![entry("a1", "a", 1.0)]];
        deliverer.pick(queue());
        let first = deliverer.answered("a1", &Delivery::Lost("offline".into()));
        assert_eq!(first.map(|rest| rest.wait), Some(Duration::from_secs(2)));
        assert!(deliverer.pick(queue()).is_empty(), "it rests");
        deliverer.again("a1");
        assert_eq!(ids(&deliverer.pick(queue())), ["a1"], "the user asked");
        let second = deliverer.answered("a1", &Delivery::Unclear);
        assert_eq!(second.map(|rest| rest.wait), Some(Duration::from_secs(4)));
        assert!(!deliverer.rested(first.map_or(0, |rest| rest.timer)), "an earlier rest");
        assert!(deliverer.rested(second.map_or(0, |rest| rest.timer)));
        assert_eq!(ids(&deliverer.pick(queue())), ["a1"]);
        deliverer.answered("a1", &Delivery::Lost("offline".into()));
        deliverer.kick();
        assert_eq!(ids(&deliverer.pick(queue())), ["a1"], "a kick ends every rest");
        assert!(deliverer.is_sending("a1"));
    }

    #[test]
    fn an_answer_says_what_the_outbox_notes() {
        let unclear = Delivery::of(Err(Failure::Unclear("late".into())));
        assert_eq!(unclear.note(), Some(Note::Unclear));
        let refused = Delivery::of(Err(Failure::Refused("gone".into())));
        assert_eq!(refused.note(), Some(Note::Refused("gone".into())));
        assert_eq!(Delivery::of(Ok(())).note(), None);
        assert_eq!(
            Failure::of(Outcome::Refused("late".into()), true),
            Some(Failure::Unclear("late".into()))
        );
        assert_eq!(Failure::of(Outcome::Done, true), None);
        assert_eq!(Failure::Lost("x".into()).into_reason(), "x");
    }

    #[test]
    fn only_the_servers_done_lets_a_prompt_leave_the_outbox() {
        assert!(Delivery::of(Ok(())).settles());
        for kept in [
            Delivery::of(Err(Failure::Unclear("late".into()))),
            Delivery::of(Err(Failure::Lost("offline".into()))),
            Delivery::of(Err(Failure::Refused("gone".into()))),
            Delivery::Sending,
        ] {
            assert!(!kept.settles(), "{kept:?} keeps it");
        }
    }

    #[test]
    fn new_threads_in_different_workspaces_do_not_wait_for_each_other() {
        let new_thread = |id: &str, workspace: &str| {
            let mut entry = entry(id, "", 1.0);
            entry.command.action = Action::NewThread {
                workspace: workspace.into(),
                agent: "claude".into(),
                prompt: Some(id.into()),
                images: Vec::new(),
            };
            entry
        };
        let mut deliverer = Deliverer::default();
        let queues = vec![vec![new_thread("n1", "mac-1")], vec![new_thread("n2", "else-1")]];
        assert_eq!(ids(&deliverer.pick(queues)), ["n1", "n2"]);
        let same = vec![vec![new_thread("n3", "mac-1")]];
        assert!(deliverer.pick(same).is_empty(), "one at a time in a workspace");
    }
}
