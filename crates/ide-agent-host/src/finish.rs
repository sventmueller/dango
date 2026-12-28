//! When a session finished (E285): its turn, compaction, every subagent and its background work have ended and it
//! stayed so for the settle of its work cycle. [`Cycle`] decides; [`Watch`] feeds it from a session's thread where no
//! tab does, as in the server.

use std::time::Duration;

use ide_thread::{EntryKind, Lane, Status, Thread, actor};

/// How long a session stays idle before it counts as finished: Claude starts the next turn by itself once a subagent,
/// a background command or a stop hook hands it something, which leaves the session idle for a moment in between.
pub const FINISHED_SETTLE: Duration = Duration::from_secs(3);

/// How long a session stays idle before it counts as finished after subagents or background work ran in its work
/// cycle: the agent often takes up their results in a new turn some seconds later.
pub const DELEGATED_SETTLE: Duration = Duration::from_secs(20);

/// A session's work cycle from the moment it got busy to a quiet that held, which decides when it finished.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Cycle {
    /// Counts the times the session's work stopped or started, which tells a pending settle whether the session
    /// stayed quiet since.
    epoch: u64,
    /// Subagents or background work ran at some point of the cycle.
    delegated: bool,
}

impl Cycle {
    /// Takes in that the session was busy before and is now, with delegated work running now; the epoch and how long
    /// to wait when it just went quiet.
    pub fn moved(&mut self, busy_before: bool, busy_now: bool, delegating: bool) -> Option<(u64, Duration)> {
        self.delegated |= delegating;
        if busy_before == busy_now {
            return None;
        }
        self.epoch = self.epoch.wrapping_add(1);
        if busy_now {
            return None;
        }
        let settle = if self.delegated {
            DELEGATED_SETTLE
        } else {
            FINISHED_SETTLE
        };
        Some((self.epoch, settle))
    }

    /// Whether the settle of `epoch` confirms that the session finished, as it is `quiet` now; a confirmed finish
    /// ends the cycle.
    pub fn settled(&mut self, epoch: u64, quiet: bool) -> bool {
        if self.epoch != epoch || !quiet {
            return false;
        }
        self.delegated = false;
        true
    }
}

/// Whether subagents or background work of the session run.
pub fn delegates(thread: &Thread) -> bool {
    ide_session::turn::running_work(thread) > 0
}

/// Whether the session works: a turn, a compaction, or delegated work.
pub fn works(thread: &Thread) -> bool {
    thread.status() != Status::Idle || thread.busy() || delegates(thread)
}

/// Whether the server alone wrote to the session, as for an automation, whose result the server tells itself.
pub fn asked_by_server(thread: &Thread) -> bool {
    let entries = thread.entries(&Lane::Main);
    let mut asked = entries.iter().filter_map(|entry| match &entry.kind {
        EntryKind::UserMessage(message) => Some(message.actor.as_ref()),
        _ => None,
    });
    let by_server = |actor: Option<&actor::Actor>| actor.is_some_and(|actor| actor.kind == actor::SERVER);
    asked.next().is_some_and(by_server) && asked.all(by_server)
}

/// What a [`Watch`] saw happen in a session's thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// The session began to wait for the user's answer.
    Waits,
    /// The session went quiet; [`Watch::settled`] with `epoch` after `after` tells whether it finished.
    Settle { epoch: u64, after: Duration },
}

/// A session's work cycle as its thread shows it, for a process that follows the session without a tab.
#[derive(Debug, Default)]
pub struct Watch {
    cycle: Cycle,
    works: bool,
    status: Option<Status>,
    finished: u64,
}

impl Watch {
    /// Takes in the thread as it is now; what began since the last look.
    pub fn observe(&mut self, thread: &Thread) -> Vec<Moment> {
        let mut moments = Vec::new();
        let status = thread.status();
        if status == Status::RequiresAction && self.status != Some(Status::RequiresAction) {
            moments.push(Moment::Waits);
        }
        self.status = Some(status);
        let works = works(thread);
        if let Some((epoch, after)) = self.cycle.moved(self.works, works, delegates(thread)) {
            moments.push(Moment::Settle { epoch, after });
        }
        self.works = works;
        moments
    }

    /// Whether the settle of `epoch` confirms a finish, with the thread as it is now.
    pub fn settled(&mut self, epoch: u64, thread: &Thread) -> bool {
        let finished = self.cycle.settled(epoch, !works(thread));
        if finished {
            self.finished += 1;
        }
        finished
    }

    /// How often the session finished.
    pub fn finished(&self) -> u64 {
        self.finished
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_thread::{ThreadId, Update};

    #[test]
    fn only_a_thread_no_person_wrote_in_is_the_servers() {
        let mut thread = Thread::new(ThreadId::new(), "claude", "/w");
        assert!(!asked_by_server(&thread));
        let mut write = |by: &str| {
            let message = ide_thread::UserMessage {
                actor: Some(actor::Actor::of(by)),
                ..Default::default()
            };
            thread.apply(Update::Put {
                lane: Lane::Main,
                key: None,
                at: std::time::SystemTime::UNIX_EPOCH,
                entry: EntryKind::UserMessage(message),
            });
            asked_by_server(&thread)
        };
        assert!(write(actor::SERVER));
        assert!(!write(actor::PHONE));
        assert!(!write(actor::SERVER), "a prompt sent again after a restart");
    }

    #[test]
    fn a_quiet_that_holds_is_one_finish() {
        let mut cycle = Cycle::default();
        assert_eq!(cycle.moved(false, true, false), None);
        let (epoch, wait) = cycle.moved(true, false, false).expect("quiet starts a settle");
        assert_eq!(wait, FINISHED_SETTLE);
        assert!(cycle.settled(epoch, true));
        assert!(!cycle.settled(epoch + 1, true), "no settle of its own");
    }

    #[test]
    fn work_that_starts_again_within_the_settle_is_no_finish() {
        let mut cycle = Cycle::default();
        cycle.moved(false, true, false);
        let (epoch, _) = cycle.moved(true, false, false).expect("settle");
        cycle.moved(false, true, false);
        assert!(!cycle.settled(epoch, true));
        let (later, _) = cycle.moved(true, false, false).expect("settle");
        assert!(!cycle.settled(later, false), "still busy as the settle ends");
    }

    #[test]
    fn delegated_work_anywhere_in_the_cycle_waits_longer_until_a_finish() {
        let mut cycle = Cycle::default();
        cycle.moved(false, true, false);
        cycle.moved(true, true, true);
        cycle.moved(true, true, false);
        let (epoch, wait) = cycle.moved(true, false, false).expect("settle");
        assert_eq!(wait, DELEGATED_SETTLE);
        cycle.moved(false, true, false);
        let (epoch_again, wait) = cycle.moved(true, false, false).expect("settle");
        assert_eq!(wait, DELEGATED_SETTLE, "the cycle goes on while no finish held");
        assert!(!cycle.settled(epoch, true));
        assert!(cycle.settled(epoch_again, true));
        cycle.moved(false, true, false);
        let (_, wait) = cycle.moved(true, false, false).expect("settle");
        assert_eq!(wait, FINISHED_SETTLE, "a finish ends the cycle");
    }

    #[test]
    fn a_watched_thread_waits_once_then_settles_into_one_finish() {
        let mut thread = Thread::new(ThreadId::from("t"), "claude", "/w");
        let mut watch = Watch::default();
        assert!(watch.observe(&thread).is_empty());
        thread.apply(Update::Status(Status::Running));
        assert!(watch.observe(&thread).is_empty());
        thread.apply(Update::Status(Status::RequiresAction));
        assert_eq!(watch.observe(&thread), [Moment::Waits]);
        assert!(watch.observe(&thread).is_empty(), "the same wait is told once");
        thread.apply(Update::Status(Status::Idle));
        let [Moment::Settle { epoch, after }] = watch.observe(&thread)[..] else {
            panic!("quiet starts a settle");
        };
        assert_eq!(after, FINISHED_SETTLE);
        assert!(watch.settled(epoch, &thread));
        assert_eq!(watch.finished(), 1);
    }
}
