//! The turn a session runs: what belongs to it alone, and its end, which a panic or a missing thread reaches as well,
//! so that the session is never left busy.

use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::time::{Instant, SystemTime};

use ide_agent_core::Turn;
use ide_thread::{ErrorKind, Notice, Status, TurnUsage, Update};

use super::{Choice, Life, SessionError, Shared, State};
use crate::chat::Cancel;
use crate::notes::Note;
use crate::store::Totals;

/// What a session does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Work {
    /// It answers the user, which tells what that took.
    Answer,
    /// It compacts the conversation.
    Compact,
}

/// A turn under way.
pub(crate) struct Running {
    cancel: Cancel,
    /// The permission requests that wait for the user, by their ids.
    asks: HashMap<String, Sender<Choice>>,
    /// The model's message of the running tool step is in the conversation but not yet in the store.
    step_unsaved: bool,
    work: Work,
    began: Instant,
    /// What the thread had used when it began.
    before: Totals,
}

impl State {
    /// Begins a turn that does `work`, over connections of its own; why it cannot.
    pub(super) fn begin(&mut self, work: Work) -> Result<Cancel, SessionError> {
        if self.life != Life::Open {
            return Err(SessionError::Closed);
        }
        if !self.turn.is_idle() {
            return Err(SessionError::Busy);
        }
        let cancel = Cancel::new();
        self.turn.started(Running {
            cancel: cancel.clone(),
            asks: HashMap::new(),
            step_unsaved: false,
            work,
            began: Instant::now(),
            before: self.totals,
        });
        self.provider = self.provider.separate();
        Ok(cancel)
    }

    fn running(&mut self) -> Option<&mut Running> {
        match &mut self.turn {
            Turn::Running { turn } => Some(turn),
            _ => None,
        }
    }

    /// Asks the turn to stop and ends its connections, also one that waits in silence.
    pub(super) fn cancel(&mut self) {
        if let Some(turn) = self.running() {
            turn.cancel.cancel();
        }
        self.provider.close();
    }

    /// Lets the request `id` wait for the user's answer, which `sender` hands on.
    pub(crate) fn await_answer(&mut self, id: &str, sender: Sender<Choice>) {
        if let Some(turn) = self.running() {
            turn.asks.insert(id.to_owned(), sender);
        }
    }

    /// Takes the request `id` out of those that wait.
    pub(crate) fn take_request(&mut self, id: &str) -> Option<Sender<Choice>> {
        self.running()?.asks.remove(id)
    }

    /// Withdraws every request that waits.
    pub(super) fn withdraw_requests(&mut self) {
        if let Some(turn) = self.running() {
            turn.asks.clear();
        }
    }

    /// Notes whether the model's message of a tool step waits to be saved with its results.
    pub(crate) fn set_step_unsaved(&mut self, unsaved: bool) {
        if let Some(turn) = self.running() {
            turn.step_unsaved = unsaved;
        }
    }

    /// Whether such a message waits, which the caller now saves.
    pub(crate) fn take_step_unsaved(&mut self) -> bool {
        self.running()
            .is_some_and(|turn| std::mem::take(&mut turn.step_unsaved))
    }
}

impl Running {
    /// What the turn took, now that the thread has used `after`; compacting tells nothing of it.
    fn took(&self, after: Totals) -> Option<TurnUsage> {
        (self.work == Work::Answer).then(|| crate::turn::turn_usage(self.before, after, self.began.elapsed()))
    }
}

impl Shared {
    /// Ends the turn whose work is done, together with the thread's status.
    pub(super) fn end_turn(&self) {
        let changes = {
            let mut state = self.lock();
            let Some(turn) = state.turn.ended() else { return };
            let mut usage = crate::turn::usage(&state);
            usage.turn = turn.took(state.totals);
            state
                .thread
                .apply_all([Update::Usage(usage), Update::Status(Status::Idle)])
        };
        self.tell_changes(changes);
    }

    /// Ends the turn that a panic broke off or no thread could run: its cards and questions end with it, calls the
    /// model waits for are answered, and the user learns of it.
    pub(super) fn break_off_turn(&self) {
        let notice = self.crashed();
        let (turn, changes) = {
            let mut state = self.lock();
            let Some(turn) = state.turn.ended() else { return };
            let answers = crate::conversation::unanswered(&state.conversation);
            state.conversation.extend(answers);
            let mut updates = state.thread.unfinished(SystemTime::now());
            updates.push(crate::turn::put_notice(state.next_key("n"), notice));
            let mut usage = crate::turn::usage(&state);
            usage.turn = turn.took(state.totals);
            updates.push(Update::Usage(usage));
            (turn, state.thread.apply_all(updates))
        };
        self.tell_changes(changes);
        turn.cancel.cancel();
        self.save();
    }

    /// The notice that an error of the agent itself ended what it did.
    pub(super) fn crashed(&self) -> Notice {
        Notice::Error {
            kind: ErrorKind::Turn,
            message: self.wording.note(&Note::Crashed),
        }
    }
}
