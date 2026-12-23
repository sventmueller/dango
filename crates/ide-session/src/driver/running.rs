//! The turn that runs, from its prompt or the checkpoint before it to its end: what its prompt waits for, how it is
//! tried again on a busy path, and how the turn ended.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ide_thread::{EntryId, Thread};

use super::Prompt;
use crate::id::TurnId;
use crate::inbox::Inbox;
use crate::turn::{self, Outcome, TurnEnd};

/// The first wait before a prompt the path was busy for goes out again; it doubles with each refusal.
const RETRY_FIRST: Duration = Duration::from_millis(30);

/// The longest wait between two tries of a prompt the path was busy for.
const RETRY_MOST: Duration = Duration::from_secs(1);

/// The wait before the next try of a prompt the path refused `refusals` times as busy.
fn retry_delay(refusals: u32) -> Duration {
    let doubled = RETRY_FIRST.saturating_mul(1 << refusals.saturating_sub(1).min(16));
    doubled.min(RETRY_MOST)
}

enum Phase {
    /// The checkpoint before its prompt is being taken.
    #[cfg_attr(
        not(feature = "checkpoints"),
        expect(dead_code, reason = "only taken with checkpoints")
    )]
    Checkpointing(Prompt),
    /// The session was still starting the turn before; the prompt goes out with the next flush.
    Retrying(Prompt),
    /// Its prompt went out.
    Sent,
}

struct Open {
    turn: TurnId,
    phase: Phase,
    /// The newest entry before the prompt; the turn's entries come after it.
    since: Option<EntryId>,
    /// Whether the session was seen working on it.
    seen: bool,
    /// Whether the user or the app stopped it.
    cancel: bool,
    announced: bool,
    /// How often the path refused its prompt as still busy with the turn before.
    busy: u32,
    /// The checkpoint taken before its prompt.
    #[cfg(feature = "checkpoints")]
    checkpoint: Option<ide_git::Checkpoint>,
}

/// What asking the turn that runs to stop comes to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Stop {
    /// No turn runs.
    Idle,
    /// Its prompt has not gone out, so it only has to end.
    Unsent,
    /// The agent has to stop it.
    Sent,
}

/// What the agent of the turn that runs does at the moment.
pub(super) struct Watched<'a> {
    pub(super) thread: &'a Thread,
    pub(super) works: bool,
    pub(super) gone: bool,
    /// Whether the thread shows the session's own notice that the agent does not react, which is no answer of the
    /// agent.
    pub(super) unheeded: bool,
}

#[derive(Default)]
pub(super) struct Running {
    open: Option<Open>,
    last_end: Option<TurnEnd>,
    /// Whether a later try of a prompt the path was busy for is set; any flush before it tries as well.
    retry_set: Arc<AtomicBool>,
}

impl Running {
    fn open(&mut self, turn: TurnId, phase: Phase) {
        self.open = Some(Open {
            turn,
            phase,
            since: None,
            seen: false,
            cancel: false,
            announced: false,
            busy: 0,
            #[cfg(feature = "checkpoints")]
            checkpoint: None,
        });
    }

    /// Begins `turn`, whose prompt goes out now.
    pub(super) fn begin(&mut self, turn: TurnId) {
        self.open(turn, Phase::Sent);
    }

    /// Begins `turn`, whose `prompt` waits for its checkpoint.
    #[cfg(feature = "checkpoints")]
    pub(super) fn begin_checkpointing(&mut self, turn: TurnId, prompt: Prompt) {
        self.open(turn, Phase::Checkpointing(prompt));
    }

    pub(super) fn turn(&self) -> Option<TurnId> {
        self.open.as_ref().map(|open| open.turn)
    }

    pub(super) fn is_idle(&self) -> bool {
        self.open.is_none()
    }

    pub(super) fn last_end(&self) -> Option<&TurnEnd> {
        self.last_end.as_ref()
    }

    /// Whether a turn runs whose prompt has not gone out.
    pub(super) fn waits(&self) -> bool {
        (self.open.as_ref()).is_some_and(|open| !matches!(open.phase, Phase::Sent))
    }

    /// The prompt of `turn`, which waited for its checkpoint and goes out now.
    #[cfg(feature = "checkpoints")]
    pub(super) fn take_checkpointed(&mut self, turn: TurnId) -> Option<Prompt> {
        let open = (self.open.as_mut()).filter(|open| open.turn == turn)?;
        match std::mem::replace(&mut open.phase, Phase::Sent) {
            Phase::Checkpointing(prompt) => Some(prompt),
            other => {
                open.phase = other;
                None
            }
        }
    }

    #[cfg(feature = "checkpoints")]
    pub(super) fn keep_checkpoint(&mut self, checkpoint: ide_git::Checkpoint) {
        if let Some(open) = self.open.as_mut() {
            open.checkpoint = Some(checkpoint);
        }
    }

    #[cfg(feature = "checkpoints")]
    pub(super) fn checkpoint(&self) -> Option<ide_git::Checkpoint> {
        self.open.as_ref()?.checkpoint.clone()
    }

    /// The prompt that the session was not ready to take, to try again now.
    pub(super) fn take_retry(&mut self) -> Option<Prompt> {
        let open = self.open.as_mut()?;
        match std::mem::replace(&mut open.phase, Phase::Sent) {
            Phase::Retrying(prompt) => Some(prompt),
            other => {
                open.phase = other;
                None
            }
        }
    }

    /// Keeps the turn's `prompt` until the next flush.
    pub(super) fn keep(&mut self, prompt: Prompt) {
        if let Some(open) = self.open.as_mut() {
            open.phase = Phase::Retrying(prompt);
        }
    }

    /// Keeps the turn's `prompt` as the path is busy and has `inbox` flush after a while, longer with each time.
    pub(super) fn keep_for_later(&mut self, prompt: Prompt, inbox: &Arc<Inbox>) {
        self.keep(prompt);
        if let Some(open) = self.open.as_mut() {
            open.busy = open.busy.saturating_add(1);
            flush_after(inbox, &self.retry_set, retry_delay(open.busy));
        }
    }

    /// The prompt went out behind the entry `since`, and the session `works` on it already; whether the turn's start
    /// is still to be told.
    pub(super) fn sent(&mut self, since: Option<EntryId>, works: bool) -> bool {
        let Some(open) = self.open.as_mut() else { return false };
        open.phase = Phase::Sent;
        open.since = since;
        open.seen = works;
        !std::mem::replace(&mut open.announced, true)
    }

    /// The user or the app stops the turn.
    pub(super) fn stop(&mut self) -> Stop {
        match self.open.as_mut() {
            None => Stop::Idle,
            Some(open) if matches!(open.phase, Phase::Sent) => {
                open.cancel = true;
                Stop::Sent
            }
            Some(_) => Stop::Unsent,
        }
    }

    /// How the turn ended, once the session rests after it or its process is gone; `None` while it goes on.
    pub(super) fn outcome(&mut self, agent: &Watched) -> Option<Outcome> {
        let open = (self.open.as_mut()).filter(|open| matches!(open.phase, Phase::Sent))?;
        open.seen |= agent.works;
        if agent.gone {
            return Some(match turn::outcome(agent.thread, open.since) {
                failed @ Outcome::Failed(_) => failed,
                _ if open.cancel => Outcome::Cancelled,
                Outcome::Cancelled => Outcome::Cancelled,
                _ => Outcome::ConnectionLost,
            });
        }
        let rests = !agent.works && agent.thread.pending_requests().is_empty();
        let answered = !agent.unheeded && turn::answered(agent.thread, open.since);
        (rests && (open.seen || answered)).then(|| turn::outcome(agent.thread, open.since))
    }

    /// Ends the turn with `outcome` while `running_work` goes on in the background; its end, and whether its prompt had
    /// gone out.
    pub(super) fn end(&mut self, outcome: Outcome, running_work: usize) -> Option<(TurnEnd, bool)> {
        let open = self.open.take()?;
        let end = TurnEnd {
            turn: open.turn,
            outcome,
            #[cfg(feature = "checkpoints")]
            checkpoint: open.checkpoint,
            running_work,
        };
        self.last_end = Some(end.clone());
        Some((end, matches!(open.phase, Phase::Sent)))
    }

    /// Takes `turn` back while its prompt did not go out, without an end; its prompt.
    pub(super) fn withdraw(&mut self, turn: TurnId) -> Option<Prompt> {
        let open = (self.open).take_if(|open| open.turn == turn && !matches!(open.phase, Phase::Sent))?;
        match open.phase {
            Phase::Checkpointing(prompt) | Phase::Retrying(prompt) => Some(prompt),
            Phase::Sent => None,
        }
    }
}

/// Has `inbox` flush after `wait`, unless `set` says that one is set already: a path's busy state may end without an
/// event.
fn flush_after(inbox: &Arc<Inbox>, set: &Arc<AtomicBool>, wait: Duration) {
    if set.swap(true, Ordering::SeqCst) {
        return;
    }
    let (theirs, woken) = (Arc::clone(set), Arc::clone(inbox));
    let spawned = std::thread::Builder::new().name("session-retry".into()).spawn(move || {
        std::thread::sleep(wait);
        theirs.store(false, Ordering::SeqCst);
        woken.poke();
    });
    if spawned.is_err() {
        set.store(false, Ordering::SeqCst);
        inbox.poke();
    }
}

#[cfg(test)]
mod tests {
    use ide_thread::ThreadId;

    use super::*;

    const TURN: TurnId = TurnId(1);

    fn thread() -> Thread {
        Thread::new(ThreadId::from("t"), "agent", "/work")
    }

    fn watched(thread: &Thread, works: bool, gone: bool) -> Watched<'_> {
        Watched {
            thread,
            works,
            gone,
            unheeded: false,
        }
    }

    #[test]
    fn a_prompt_the_path_is_busy_for_waits_longer_each_time_up_to_a_second() {
        assert_eq!(retry_delay(1), RETRY_FIRST);
        assert_eq!(retry_delay(2), RETRY_FIRST * 2);
        assert_eq!(retry_delay(3), RETRY_FIRST * 4);
        assert_eq!(retry_delay(7), RETRY_MOST);
        assert_eq!(retry_delay(u32::MAX), RETRY_MOST);
    }

    #[test]
    fn a_turn_ends_only_after_the_session_was_seen_working_on_it() {
        let (mut running, thread) = (Running::default(), thread());
        running.begin(TURN);
        assert!(running.sent(None, false), "its start is told once");
        assert!(!running.sent(None, false));
        assert_eq!(running.outcome(&watched(&thread, false, false)), None);
        assert_eq!(running.outcome(&watched(&thread, true, false)), None);
        assert!(running.outcome(&watched(&thread, false, false)).is_some());
    }

    #[test]
    fn a_turn_whose_agent_is_gone_was_cancelled_or_lost() {
        let (mut running, thread) = (Running::default(), thread());
        running.begin(TURN);
        let gone = watched(&thread, false, true);
        assert_eq!(running.outcome(&gone), Some(Outcome::ConnectionLost));
        assert_eq!(running.stop(), Stop::Sent);
        assert_eq!(running.outcome(&gone), Some(Outcome::Cancelled));
        let (end, sent) = running.end(Outcome::Cancelled, 0).unwrap();
        assert!(sent && running.is_idle());
        assert_eq!(running.last_end(), Some(&end));
        assert!(running.end(Outcome::Cancelled, 0).is_none());
    }

    #[test]
    fn a_kept_prompt_goes_again_once_and_can_be_taken_back_until_it_went() {
        let mut running = Running::default();
        assert_eq!(running.stop(), Stop::Idle);
        running.begin(TURN);
        assert!(running.withdraw(TURN).is_none(), "it is on its way");
        running.keep(Prompt::new("again"));
        assert!(running.waits());
        assert_eq!(running.stop(), Stop::Unsent);
        assert!(running.outcome(&watched(&thread(), false, true)).is_none());
        assert_eq!(running.take_retry(), Some(Prompt::new("again")));
        assert!(running.take_retry().is_none() && !running.waits());
        running.keep(Prompt::new("again"));
        assert!(running.withdraw(TurnId(2)).is_none());
        assert_eq!(running.withdraw(TURN), Some(Prompt::new("again")));
        assert!(running.is_idle() && running.last_end().is_none());
    }
}
