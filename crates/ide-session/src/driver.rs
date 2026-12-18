//! One session's driver (E165). It lives on the main thread, as an AI tab does; its session reports on threads of its
//! own into the driver's inbox, and the app's hop to the main thread has it take the inbox in (`flush`). It holds the
//! prompts that wait, takes the checkpoint before each one where the feature `checkpoints` is on, answers requests by
//! its rule, ends every turn with a typed result and fans everything out to its subscribers.

#[cfg(feature = "checkpoints")]
mod checkpoints;
mod claude;
mod delivery;
#[cfg(feature = "orders")]
mod orders;
mod paths;
mod requests;

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ide_agent_core::AgentError;
use ide_core::explain::Explained;
use ide_process::Supervisor;
use ide_thread::{EntryId, Thread, UserMessage};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::backend::{Backend, GRACE};
use crate::feed::{Batch, Feeds, Signal};
use crate::id::{SessionId, SubscriberId, TurnId};
use crate::inbox::{Inbound, Inbox};
use crate::launch::{Launch, LaunchError, PathKind};
use crate::registry::Wake;
use crate::rule::RequestRule;
use crate::turn::{self, Outcome, TurnEnd};

pub use delivery::Delivery;
pub use requests::AnswerError;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Prompt {
    pub message: UserMessage,
    /// A JSON schema the final answer follows (C63); only Codex takes one.
    pub schema: Option<Value>,
    /// Unsaved editor contents by path, which the checkpoint before the prompt keeps.
    #[cfg(feature = "checkpoints")]
    pub buffers: Vec<(PathBuf, Vec<u8>)>,
}

impl Prompt {
    pub fn new(text: impl Into<String>) -> Prompt {
        Prompt {
            message: UserMessage {
                text: text.into(),
                ..UserMessage::default()
            },
            ..Prompt::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendError {
    /// The session has ended or is being stopped.
    Ended,
    /// The path takes no schema for an answer.
    NoSchema(PathKind),
    /// The path refused the message, in its own words.
    Refused(String),
    /// Too many prompts wait already (E435).
    Full,
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SendError::Ended => f.write_str("the session has ended"),
            SendError::NoSchema(path) => write!(f, "{path:?} takes no schema for its answer"),
            SendError::Refused(why) => f.write_str(why),
            SendError::Full => f.write_str("too many prompts wait for the session"),
        }
    }
}

impl std::error::Error for SendError {}

/// Where the path's event stream stands (C62).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamState {
    /// Every event arrives.
    Live,
    /// It broke off; events may be missing.
    Gap,
    /// Messages, requests and usage are being read again.
    Resyncing,
    /// Reading them again failed; `Driver::resync` tries again.
    Paused(String),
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
    Running,
}

/// The turn that runs.
struct Open {
    turn: TurnId,
    phase: Phase,
    /// The newest entry before the prompt; the turn's entries come after it.
    since: Option<EntryId>,
    /// Whether the session was seen working on it.
    running_seen: bool,
    /// Whether the user or the app stopped it.
    cancel: bool,
    /// Whether `Signal::TurnStarted` went out for it.
    announced: bool,
    /// How often the path refused its prompt as still busy with the turn before.
    busy: u32,
    /// The checkpoint taken before its prompt.
    #[cfg(feature = "checkpoints")]
    checkpoint: Option<ide_git::Checkpoint>,
}

impl Open {
    fn new(turn: TurnId, phase: Phase) -> Open {
        Open {
            turn,
            phase,
            since: None,
            running_seen: false,
            cancel: false,
            announced: false,
            busy: 0,
            #[cfg(feature = "checkpoints")]
            checkpoint: None,
        }
    }
}

/// The first wait before a prompt the path was busy for goes out again; it doubles with each refusal.
const RETRY_FIRST: Duration = Duration::from_millis(30);

/// The longest wait between two tries of a prompt the path was busy for.
const RETRY_MOST: Duration = Duration::from_secs(1);

/// The wait before the next try of a prompt the path refused `refusals` times as busy.
fn retry_delay(refusals: u32) -> Duration {
    let doubled = RETRY_FIRST.saturating_mul(1 << refusals.saturating_sub(1).min(16));
    doubled.min(RETRY_MOST)
}

pub struct Driver {
    id: SessionId,
    kind: PathKind,
    folder: PathBuf,
    /// The environment the agent was started with, which the overlays' writers run with in the server.
    env: Vec<(String, String)>,
    backend: Backend,
    inbox: Arc<Inbox>,
    thread: Arc<Thread>,
    feeds: Feeds,
    rule: Box<dyn RequestRule>,
    /// The work order the session works on; the user's session when `None`.
    #[cfg(feature = "orders")]
    order: Option<crate::order::Order>,
    #[cfg(feature = "checkpoints")]
    checkpointer: Option<crate::checkpoint::Checkpointer>,
    next_turn: u64,
    open: Option<Open>,
    queue: VecDeque<(TurnId, Prompt)>,
    last_end: Option<TurnEnd>,
    /// The requests the rule saw, and those of them it left to the user.
    handled: HashSet<String>,
    left: HashSet<String>,
    stream: StreamState,
    ready: bool,
    ended: bool,
    stopping: bool,
    /// Signals of calls outside a flush, which the next flush publishes.
    outbox: Vec<Signal>,
    /// Whether a later try of a prompt the path was busy for is set; any flush before it tries as well.
    retry_set: Arc<AtomicBool>,
    deliveries: delivery::Deliveries,
    /// The prompts sent into a turn that the agent has not taken yet, by their keys in the session.
    held: Vec<(TurnId, String)>,
    /// The turn of the last message [`Driver::steer`] sent that did not reach the agent at once.
    steered: Option<TurnId>,
    generation: u64,
}

impl Driver {
    /// Starts the session `launch` describes as `id`, answering its requests by `rule`; `wake` brings the driver's
    /// flush onto the main thread.
    pub(crate) fn start(
        id: SessionId,
        launch: Launch,
        rule: Box<dyn RequestRule>,
        supervisor: &Supervisor,
        wake: Arc<dyn Wake>,
    ) -> Result<Driver, LaunchError> {
        let inbox = Inbox::new(id, wake);
        let kind = launch.path.kind();
        let folder = launch.folder.clone();
        let env = launch.env.clone();
        #[cfg(feature = "orders")]
        let order = launch.order.clone();
        #[cfg(feature = "checkpoints")]
        let git = launch.git.clone();
        let backend = crate::start::start(launch, supervisor, &inbox)?;
        let thread = backend.snapshot();
        #[cfg(feature = "checkpoints")]
        let checkpointer = git.map(|git| {
            #[cfg(feature = "orders")]
            let name = (order.as_ref()).map_or_else(|| thread.id().to_string(), crate::order::Order::checkpoint_thread);
            #[cfg(not(feature = "orders"))]
            let name = thread.id().to_string();
            crate::checkpoint::Checkpointer::new(git, folder.clone(), name)
        });
        inbox.poke();
        let generation = delivery::new_generation();
        Ok(Driver {
            id,
            kind,
            folder,
            env,
            backend,
            inbox,
            thread,
            feeds: Feeds::new(generation),
            rule,
            #[cfg(feature = "orders")]
            order,
            #[cfg(feature = "checkpoints")]
            checkpointer,
            next_turn: 0,
            open: None,
            queue: VecDeque::new(),
            last_end: None,
            handled: HashSet::new(),
            left: HashSet::new(),
            stream: StreamState::Live,
            ready: false,
            ended: false,
            stopping: false,
            outbox: Vec::new(),
            retry_set: Arc::new(AtomicBool::new(false)),
            deliveries: delivery::Deliveries::default(),
            held: Vec::new(),
            steered: None,
            generation,
        })
    }

    /// The registry's id of the session.
    pub fn id(&self) -> SessionId {
        self.id
    }

    pub fn kind(&self) -> PathKind {
        self.kind
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The thread as of the last flush.
    pub fn thread(&self) -> &Thread {
        &self.thread
    }

    pub(crate) fn shared_thread(&self) -> Arc<Thread> {
        Arc::clone(&self.thread)
    }

    pub(crate) fn env(&self) -> &[(String, String)] {
        &self.env
    }

    /// The agent's id of the conversation, which resuming names, once it has one.
    pub fn session_id(&self) -> Option<&str> {
        self.thread.session()
    }

    /// Whether the session is open and takes prompts.
    pub fn is_ready(&self) -> bool {
        self.ready && !self.ended && !self.stopping
    }

    /// Whether the agent's process ended or the session was stopped.
    pub fn is_ended(&self) -> bool {
        self.ended || self.stopping
    }

    /// Whether the session is being stopped; one whose process ended on its own is still followed, to say why.
    pub(crate) fn is_stopping(&self) -> bool {
        self.stopping
    }

    /// The turn that runs, from its prompt, or the checkpoint before it, to its end.
    pub fn turn(&self) -> Option<TurnId> {
        self.open.as_ref().map(|open| open.turn)
    }

    /// How many prompts wait for the turn that runs.
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// The end of the last turn that ended.
    pub fn last_end(&self) -> Option<&TurnEnd> {
        self.last_end.as_ref()
    }

    /// Where the event stream stands.
    pub fn stream(&self) -> &StreamState {
        &self.stream
    }

    /// How many subagents and background items run.
    pub fn running_work(&self) -> usize {
        turn::running_work(&self.thread)
    }

    /// Whether anything of the session works: a turn, a prompt that waits, a subagent or background item, a
    /// compaction; what the question before quitting and the activity view count (C58, E286).
    pub fn is_working(&self) -> bool {
        !self.is_ended()
            && (self.open.is_some() || !self.queue.is_empty() || self.running_work() > 0 || compacting(&self.thread))
    }

    /// Hands `prompt` over: it goes out once the session takes prompts and no turn runs, after the checkpoint where
    /// one is taken.
    pub fn send(&mut self, prompt: Prompt) -> Result<TurnId, SendError> {
        if self.is_ended() {
            return Err(SendError::Ended);
        }
        if prompt.schema.is_some() && !self.backend.takes_schema() {
            return Err(SendError::NoSchema(self.kind));
        }
        if !self.has_room(&prompt) {
            return Err(SendError::Full);
        }
        self.next_turn += 1;
        let turn = TurnId(self.next_turn);
        self.deliveries.waiting(turn);
        self.queue.push_back((turn, prompt));
        let mut signals = Vec::new();
        self.advance(&mut signals);
        self.later(signals);
        Ok(turn)
    }

    /// Stops the turn that runs; background work goes on (E23). A prompt still waiting for its checkpoint, or one the
    /// session was still busy for, does not go out. For the user, it also stops a turn the agent began by itself, as
    /// an agent tab does.
    pub fn stop_turn(&mut self) {
        let user = self.for_user();
        let Some(open) = self.open.as_mut() else {
            if user {
                self.backend.cancel();
            }
            return;
        };
        match open.phase {
            Phase::Checkpointing(_) | Phase::Retrying(_) => {
                let mut signals = Vec::new();
                self.end_turn(Outcome::Cancelled, &mut signals);
                self.later(signals);
                if user && self.agent_works() {
                    self.backend.cancel();
                }
            }
            Phase::Running => {
                open.cancel = true;
                self.backend.cancel();
            }
        }
    }

    /// Whether the agent works on a turn as its session stands now, not as of the last flush.
    fn agent_works(&self) -> bool {
        self.backend.busy() || self.backend.snapshot().busy()
    }

    /// Drops the prompts that wait; each of their turns ends as cancelled. How many there were.
    pub fn clear_queue(&mut self) -> usize {
        let dropped: Vec<Signal> = self
            .queue
            .drain(..)
            .map(|(turn, _)| cancelled(turn, &self.thread))
            .collect();
        let count = dropped.len();
        self.later(dropped);
        count
    }

    /// Stops the subagents and background items that run, where the path can; how many it asked to stop.
    pub fn stop_background(&mut self) -> usize {
        let subagents = (self.thread.subagents().iter())
            .filter(|s| !s.status.is_final())
            .filter_map(|s| s.task_id.clone());
        let background = (self.thread.background().iter())
            .filter(|b| !b.status.is_final() && !b.ambient)
            .map(|b| b.id.clone());
        let tasks: Vec<String> = subagents.chain(background).collect();
        tasks.iter().filter(|task| self.backend.stop_task(task)).count()
    }

    /// Stops the subagent or background item `task` alone; false where the path cannot.
    pub fn stop_task(&mut self, task: &str) -> bool {
        self.backend.stop_task(task)
    }

    /// Switches the session's model while it runs (E184); the path's words where it cannot. Where the agent refuses
    /// later, the session tells it as a failure.
    pub fn set_model(&mut self, model: &str) -> Result<(), AgentError> {
        if self.is_ended() {
            return Err(AgentError::new(
                ide_agent_core::ErrorKind::Closed,
                SendError::Ended.to_string(),
            ));
        }
        self.backend.set_model(model)
    }

    /// What the agent's own CLI offers, such as the models a view lets the user switch to; `None` on the paths whose
    /// sessions offer their settings as an ACP agent's.
    pub fn offer(&self) -> Option<crate::Offer> {
        self.backend
            .get::<ide_claude::Session>()
            .map(|session| crate::Offer::of_claude(session.capabilities()))
    }

    /// Ends the session and its process; the turn that runs and the prompts that wait end as cancelled.
    pub fn stop(&mut self) {
        if self.stopping {
            return;
        }
        self.stopping = true;
        self.backend.stop(GRACE);
        let mut signals = Vec::new();
        if self.open.is_some() {
            self.end_turn(Outcome::Cancelled, &mut signals);
        }
        signals.extend(self.queue.drain(..).map(|(turn, _)| cancelled(turn, &self.thread)));
        self.later(signals);
    }

    /// Reads messages, waiting requests and usage from the agent again, as after a gap whose reading failed (C62).
    pub fn resync(&mut self) {
        self.begin_resync();
    }

    /// A new subscriber; its first batch, which `take` hands out at once, is the snapshot.
    pub fn subscribe(&mut self) -> SubscriberId {
        self.feeds.subscribe()
    }

    /// What waits for `subscriber`, emptied; `None` for one that unsubscribed.
    pub fn take(&mut self, subscriber: SubscriberId) -> Option<Batch> {
        self.feeds.take(subscriber, &self.thread)
    }

    /// Ends `subscriber`'s feed, as its view closes; the session runs on while another subscriber follows it, and
    /// the registry ends it at the flush this asks for once none does.
    pub fn unsubscribe(&mut self, subscriber: SubscriberId) -> bool {
        let left = self.feeds.unsubscribe(subscriber);
        if left && self.feeds.len() == 0 {
            self.inbox.poke();
        }
        left
    }

    pub fn subscribers(&self) -> usize {
        self.feeds.len()
    }

    /// Takes in what the session and the workers reported since the last flush, on the main thread; the subscribers
    /// whose feed was empty and now holds a batch, which the app tells.
    pub fn flush(&mut self) -> Vec<SubscriberId> {
        let mut pending = self.inbox.take();
        let mut signals = std::mem::take(&mut self.outbox);
        for inbound in pending.inbound.drain(..) {
            self.take_in(inbound, &mut signals);
        }
        self.thread = self.backend.snapshot();
        self.settle_held();
        if !self.ready && !self.is_ended() && self.backend.is_ready() {
            self.ready = true;
            signals.push(Signal::Ready);
        }
        self.decide_requests(&mut signals);
        self.check_turn(&mut signals);
        self.retry(&mut signals);
        self.advance(&mut signals);
        let changes = pending.changes.take();
        self.publish(&changes, &signals)
    }

    /// Publishes `signals` with the next flush.
    fn later(&mut self, signals: Vec<Signal>) {
        if !signals.is_empty() {
            self.outbox.extend(signals);
            self.inbox.poke();
        }
    }

    fn take_in(&mut self, inbound: Inbound, signals: &mut Vec<Signal>) {
        match inbound {
            Inbound::Capabilities => signals.push(Signal::Capabilities),
            Inbound::Failed { message, kind } => signals.push(Signal::Failed { message, kind }),
            Inbound::Ended { stderr } => {
                self.ended = true;
                signals.push(Signal::Ended { stderr });
            }
            Inbound::Gap => {
                if !matches!(self.stream, StreamState::Paused(_)) {
                    self.stream = StreamState::Gap;
                }
                signals.push(Signal::StreamGap);
            }
            Inbound::Resumed => self.begin_resync(),
            Inbound::Resynced(Ok(())) => {
                if self.stream == StreamState::Resyncing {
                    self.stream = StreamState::Live;
                }
                signals.push(Signal::Resynced);
            }
            Inbound::Resynced(Err(error)) => {
                let message = error.text;
                self.stream = StreamState::Paused(message.clone());
                signals.push(Signal::NeedsPause(message));
            }
            Inbound::RemoteControl => signals.push(Signal::RemoteControl),
            Inbound::SignIn { server, outcome } => signals.push(Signal::SignIn { server, outcome }),
            #[cfg(feature = "checkpoints")]
            Inbound::Checkpoint(report) => self.checkpoint_report(report, signals),
            #[cfg(feature = "own-agent")]
            Inbound::RuleAdded(rule) => signals.push(Signal::RuleAdded(rule)),
        }
    }

    fn begin_resync(&mut self) {
        if self.stream == StreamState::Resyncing || self.is_ended() {
            return;
        }
        let inbox = self.inbox.clone();
        self.stream = if self
            .backend
            .resync(Box::new(move |result| inbox.push(Inbound::Resynced(result))))
        {
            StreamState::Resyncing
        } else {
            StreamState::Live
        };
    }

    /// Ends the turn that runs once the session rests after it, or its process is gone.
    fn check_turn(&mut self, signals: &mut Vec<Signal>) {
        let Some(open) = self.open.as_mut() else { return };
        if !matches!(open.phase, Phase::Running) {
            return;
        }
        let busy = self.backend.busy() || self.thread.busy();
        if busy {
            open.running_seen = true;
        }
        if self.ended || self.backend.is_ended() {
            let outcome = match turn::outcome(&self.thread, open.since) {
                failed @ Outcome::Failed(_) => failed,
                _ if open.cancel => Outcome::Cancelled,
                Outcome::Cancelled => Outcome::Cancelled,
                _ => Outcome::ConnectionLost,
            };
            return self.end_turn(outcome, signals);
        }
        let rests = !busy && self.thread.pending_requests().is_empty();
        if rests && (open.running_seen || turn::answered(&self.thread, open.since)) {
            let outcome = turn::outcome(&self.thread, open.since);
            self.end_turn(outcome, signals);
        }
    }

    fn end_turn(&mut self, outcome: Outcome, signals: &mut Vec<Signal>) {
        let Some(open) = self.open.take() else { return };
        #[cfg(feature = "checkpoints")]
        self.finish_checkpoint(&open);
        let end = TurnEnd {
            turn: open.turn,
            outcome,
            #[cfg(feature = "checkpoints")]
            checkpoint: open.checkpoint,
            running_work: turn::running_work(&self.thread),
        };
        self.last_end = Some(end.clone());
        signals.push(Signal::TurnEnded(end));
    }

    /// Starts the next prompt that waits, when no turn runs and the session takes prompts. A gap in the stream holds
    /// nothing: only OpenCode's stream breaks off, and OpenCode takes no order, while the user's session goes on and
    /// is reconciled once the stream is back (C62).
    fn advance(&mut self, signals: &mut Vec<Signal>) {
        // A prompt never goes out while the agent compacts, also outside a turn (E286); its end flushes again.
        if self.open.is_some() || self.queue.is_empty() || !self.is_ready() || compacting(&self.thread) {
            return;
        }
        let Some((turn, prompt)) = self.queue.pop_front() else {
            return;
        };
        #[cfg(feature = "checkpoints")]
        let Some(prompt) = self.checkpoint(turn, prompt) else {
            return;
        };
        self.open = Some(Open::new(turn, Phase::Running));
        self.deliver(prompt, signals);
    }

    /// Sends the prompt of the open turn; a session still starting the turn before gets it with the next flush.
    fn deliver(&mut self, prompt: Prompt, signals: &mut Vec<Signal>) {
        if self.open.is_none() {
            return;
        }
        let since = turn::last_entry(&self.backend.snapshot());
        let sent = self.backend.send(prompt.message.clone(), prompt.schema.clone());
        let working = self.backend.busy() || self.backend.snapshot().busy();
        let Some(open) = self.open.as_mut() else { return };
        let sent = match sent {
            Err(error) if error.is_busy() => {
                open.phase = Phase::Retrying(prompt);
                open.busy += 1;
                let wait = retry_delay(open.busy);
                self.retry_after(wait);
                return;
            }
            Ok(id) => Ok(id),
            Err(error) => Err(Explained(error.text)),
        };
        open.phase = Phase::Running;
        open.since = since;
        open.running_seen = working;
        if !std::mem::replace(&mut open.announced, true) {
            signals.push(Signal::TurnStarted(open.turn));
        }
        signals.push(Signal::Delivered {
            turn: open.turn,
            sent: sent.clone(),
            #[cfg(feature = "checkpoints")]
            checkpoint: open.checkpoint.clone(),
        });
        if let Err(Explained(message)) = sent {
            self.end_turn(Outcome::Failed(message), signals);
        }
    }

    /// Has a flush come after `wait`, unless one is set already: a path's busy state may end without an event.
    fn retry_after(&self, wait: Duration) {
        if self.retry_set.swap(true, Ordering::SeqCst) {
            return;
        }
        let set = self.retry_set.clone();
        let inbox = self.inbox.clone();
        let spawned = std::thread::Builder::new().name("session-retry".into()).spawn(move || {
            std::thread::sleep(wait);
            set.store(false, Ordering::SeqCst);
            inbox.poke();
        });
        if spawned.is_err() {
            self.retry_set.store(false, Ordering::SeqCst);
            self.inbox.poke();
        }
    }

    /// Sends a prompt again that the session was not ready to take.
    fn retry(&mut self, signals: &mut Vec<Signal>) {
        let Some(open) = self.open.as_mut() else { return };
        if !matches!(open.phase, Phase::Retrying(_)) {
            return;
        }
        let Phase::Retrying(prompt) = std::mem::replace(&mut open.phase, Phase::Running) else {
            return;
        };
        self.deliver(prompt, signals);
    }
}

#[cfg(not(feature = "orders"))]
impl Driver {
    /// Whether the session works for the user rather than an order; without orders, always.
    fn for_user(&self) -> bool {
        true
    }
}

/// Whether the agent of `thread` compacts its conversation.
fn compacting(thread: &Thread) -> bool {
    thread.activity() == Some(ide_thread::Activity::Compacting)
}

/// The end of a turn whose prompt never went out.
fn cancelled(turn: TurnId, thread: &Thread) -> Signal {
    Signal::TurnEnded(TurnEnd {
        turn,
        outcome: Outcome::Cancelled,
        #[cfg(feature = "checkpoints")]
        checkpoint: None,
        running_work: turn::running_work(thread),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prompt_the_path_is_busy_for_waits_longer_each_time_up_to_a_second() {
        assert_eq!(retry_delay(1), RETRY_FIRST);
        assert_eq!(retry_delay(2), RETRY_FIRST * 2);
        assert_eq!(retry_delay(3), RETRY_FIRST * 4);
        assert_eq!(retry_delay(7), RETRY_MOST);
        assert_eq!(retry_delay(u32::MAX), RETRY_MOST);
    }
}
