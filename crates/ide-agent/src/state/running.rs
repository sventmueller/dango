//! The turn a session runs: what belongs to it alone, and its end, which a panic or a missing thread reaches as well,
//! so that the session is never left busy.

use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::time::{Instant, SystemTime};

use ide_agent_core::Turn;
use ide_thread::{
    Decision, EntryKind, ErrorKind, Lane, Notice, PermissionOption, PermissionRequest, RequestState, Status, TurnUsage,
    Update,
};

use super::tally::{turn_usage, usage};
use super::{Choice, Life, SessionError, Shared, State, put_notice};
use crate::chat::Cancel;
use crate::notes::{Note, ToolNote};
use crate::policy::{Rule, Widen};
use crate::store::Totals;

/// What a session does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Work {
    /// It answers the user, which tells what that took.
    Answer,
    /// It compacts the conversation.
    Compact,
}

/// A permission request that waits for the user, with what an answer brings about.
pub(crate) struct Waiting {
    /// Tells the turn whether the call may run.
    pub(crate) sender: Sender<Result<(), ToolNote>>,
    pub(crate) options: Vec<PermissionOption>,
    /// The rule for the project that always allowing it stores.
    pub(crate) rule: Option<Rule>,
    /// The rights beyond the sandbox that always allowing it grants the thread.
    pub(crate) widen: Option<Widen>,
}

/// A turn under way.
pub(crate) struct Running {
    cancel: Cancel,
    /// The permission requests that wait for the user, by their ids.
    asks: HashMap<String, Waiting>,
    /// The model's message of the running tool step is in the conversation but not yet in the store.
    step_unsaved: bool,
    work: Work,
    began: Instant,
    /// What the thread had used when it began.
    before: Totals,
}

impl State {
    /// Begins a turn that does `work`, over connections of its own; why it cannot.
    pub(crate) fn begin(&mut self, work: Work) -> Result<Cancel, SessionError> {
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

    /// Asks the turn to stop, withdraws what it asks and ends its connections, also one that waits in silence; what
    /// that changes in the thread.
    pub(crate) fn cancel(&mut self) -> Vec<Update> {
        let mut updates = Vec::new();
        if let Some(turn) = self.running() {
            turn.cancel.cancel();
            updates.extend(turn.asks.drain().map(|(key, _)| Update::Resolve {
                key,
                state: RequestState::Withdrawn,
            }));
            if !updates.is_empty() {
                updates.push(Update::Status(Status::Running));
            }
        }
        self.provider.close();
        updates
    }

    /// Lets the request `id` wait for the user's answer; false when the turn was stopped and asks nothing any more.
    fn await_answer(&mut self, id: &str, waiting: Waiting) -> bool {
        match self.running() {
            Some(turn) if !turn.cancel.is_cancelled() => {
                turn.asks.insert(id.to_owned(), waiting);
                true
            }
            _ => false,
        }
    }

    /// Answers the request `id` with `choice`: what that changes in the thread, and the rule it stores.
    pub(crate) fn answer(&mut self, id: &str, choice: Choice) -> Result<(Vec<Update>, Option<Rule>), SessionError> {
        let turn = self.running().ok_or(SessionError::NoRequest)?;
        let waiting = turn.asks.remove(id).ok_or(SessionError::NoRequest)?;
        let picked = match choice {
            Choice::Option(n) => waiting.options.get(n),
            Choice::Dismiss => None,
        };
        let always = matches!(picked, Some(PermissionOption::AllowAlways { .. }));
        let allowed = always || matches!(picked, Some(PermissionOption::AllowOnce));
        let decision = if allowed {
            Decision::Allowed { always, edited: false }
        } else {
            Decision::Denied { message: None }
        };
        let rule = waiting.rule.filter(|_| always);
        if always {
            self.policy.grants.extend(waiting.widen.map(|widen| widen.grant));
            self.policy.rules.extend(rule.clone());
        }
        // The turn waits for this as long as the request is open.
        let _ = waiting
            .sender
            .send(if allowed { Ok(()) } else { Err(ToolNote::Declined) });
        let updates = vec![
            Update::Resolve {
                key: id.to_owned(),
                state: RequestState::Decided(decision),
            },
            Update::Status(Status::Running),
        ];
        Ok((updates, rule))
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
        (self.work == Work::Answer).then(|| turn_usage(self.before, after, self.began.elapsed()))
    }
}

impl Shared {
    /// Lets the request `card` makes of its new id, which starts with `prefix`, wait for the user; a turn that was
    /// stopped asks nothing any more.
    pub(crate) fn request(&self, prefix: &str, waiting: Waiting, card: impl FnOnce(String) -> PermissionRequest) {
        self.update(|state| {
            let id = state.next_key(prefix);
            if !state.await_answer(&id, waiting) {
                return Vec::new();
            }
            vec![
                Update::Put {
                    lane: Lane::Main,
                    key: Some(id.clone()),
                    at: SystemTime::now(),
                    entry: EntryKind::PermissionRequest(card(id)),
                },
                Update::Status(Status::RequiresAction),
            ]
        });
    }

    /// Ends the turn whose work is done, together with the thread's status.
    pub(crate) fn end_turn(&self) {
        self.update(|state| {
            let Some(turn) = state.turn.ended() else {
                return Vec::new();
            };
            let mut usage = usage(state);
            usage.turn = turn.took(state.totals);
            vec![Update::Usage(usage), Update::Status(Status::Idle)]
        });
    }

    /// Ends the turn that a panic broke off or no thread could run: its cards and questions end with it, calls the
    /// model waits for are answered, and the user learns of it.
    pub(crate) fn break_off_turn(&self) {
        let notice = self.crashed();
        let turn = self.change(|state| {
            let Some(turn) = state.turn.ended() else {
                return (Vec::new(), None);
            };
            let answers = crate::conversation::unanswered(&state.conversation);
            state.conversation.extend(answers);
            let mut updates = state.thread.unfinished(SystemTime::now());
            updates.push(put_notice(state.next_key("n"), notice));
            let mut usage = usage(state);
            usage.turn = turn.took(state.totals);
            updates.push(Update::Usage(usage));
            (updates, Some(turn))
        });
        let Some(turn) = turn else { return };
        turn.cancel.cancel();
        self.save();
    }

    /// The notice that an error of the agent itself ended what it did.
    pub(crate) fn crashed(&self) -> Notice {
        Notice::Error {
            kind: ErrorKind::Turn,
            message: self.wording.note(&Note::Crashed),
        }
    }
}
