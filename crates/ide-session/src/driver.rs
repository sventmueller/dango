//! One session's driver (E165). It lives on the main thread, as an AI tab does; its session reports on threads of its
//! own into the driver's inbox, and the app's hop to the main thread has it take the inbox in (`flush`). It holds the
//! prompts that wait, takes the checkpoint before each one where the feature `checkpoints` is on, answers requests by
//! its rule, ends every turn with a typed result and fans everything out to its subscribers. Each of these is a type of
//! its own with its fields and rules; the driver tells one what another came to.

mod agent;
#[cfg(feature = "checkpoints")]
mod checkpoints;
mod claude;
mod delivery;
mod failure;
mod handover;
mod held;
mod life;
mod outgoing;
mod paths;
#[cfg(test)]
mod property_tests;
mod publisher;
mod requests;
mod restart;
mod running;
mod stopping;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_agent_core::{Acceptance, AgentError};
use ide_core::explain::Explained;
#[cfg(feature = "checkpoints")]
use ide_core::json::{As, Bytes, List, named_fields};
use ide_core::timer::Clock;
use ide_process::Supervisor;
use ide_thread::{Thread, Update, UserMessage};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::backend::GRACE;
use crate::feed::{Batch, Marked, Signal};
use crate::id::{SessionId, SubscriberId, TurnId};
use crate::inbox::{Inbound, Inbox, Wake};
use crate::launch::{Launch, LaunchError, PickedModel};
use crate::path::PathKind;
use crate::rule::RequestRule;
use crate::turn::{self, Outcome, TurnEnd};

pub use delivery::Delivery;
pub use failure::SendError;
pub use handover::Gate;
pub use requests::{AnswerError, PermissionReply};
pub use restart::TrustGate;

use agent::Agent;
use failure::{ended, told};
use life::Life;
use outgoing::Outgoing;
use publisher::Publisher;
use restart::Restart;
use running::{Running, Watched};

#[cfg(feature = "checkpoints")]
named_fields! {
    /// What an editor holds of a file that is not saved.
    Buffer { path: PathBuf, content: Vec<u8> as Bytes }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Prompt {
    pub message: UserMessage,
    /// A JSON schema the final answer follows (C63); only Codex takes one.
    pub schema: Option<Value>,
    /// Unsaved editor contents by path, which the checkpoint before the prompt keeps.
    #[cfg(feature = "checkpoints")]
    #[serde(default, with = "As::<List<Buffer>>")]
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

pub struct Driver {
    id: SessionId,
    kind: PathKind,
    folder: PathBuf,
    /// The environment the agent was started with, which the overlays' writers run with in the server.
    env: Vec<(String, String)>,
    /// The work order the session works on; the user's session when `None`.
    #[cfg(feature = "orders")]
    order: Option<crate::order::Order>,
    /// What the workers report to, and what flushes the driver.
    inbox: Arc<Inbox>,
    agent: Agent,
    life: Life,
    stream: StreamState,
    requests: requests::Requests,
    #[cfg(feature = "checkpoints")]
    checkpoints: checkpoints::Checkpoints,
    outgoing: Outgoing,
    running: Running,
    publisher: Publisher,
    patience: stopping::Patience,
    restart: Restart,
    told: handover::Told,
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
        clock: Arc<dyn Clock>,
    ) -> Result<Driver, LaunchError> {
        let inbox = Inbox::new(id, wake);
        let reports = inbox.renewed();
        let kind = launch.path.kind();
        let folder = launch.folder.clone();
        let env = launch.env.clone();
        #[cfg(feature = "orders")]
        let order = launch.order.clone();
        #[cfg(feature = "checkpoints")]
        let git = launch.git.clone();
        let patience = stopping::Patience::new(clock.clone());
        let restart = Restart::new(launch.again(), supervisor.clone(), clock);
        let agent = Agent::new(crate::start::start(launch, supervisor, &reports)?, reports);
        #[cfg(feature = "checkpoints")]
        let checkpointer = git.map(|git| {
            #[cfg(feature = "orders")]
            let name =
                (order.as_ref()).map_or_else(|| agent.seen().id().to_string(), crate::order::Order::checkpoint_thread);
            #[cfg(not(feature = "orders"))]
            let name = agent.seen().id().to_string();
            crate::checkpoint::Checkpointer::new(git, folder.clone(), name)
        });
        inbox.poke();
        Ok(Driver {
            id,
            kind,
            folder,
            env,
            #[cfg(feature = "orders")]
            order,
            #[cfg(feature = "checkpoints")]
            checkpoints: checkpoints::Checkpoints::new(checkpointer, inbox.clone()),
            publisher: Publisher::new(inbox.clone()),
            inbox,
            agent,
            life: Life::default(),
            stream: StreamState::Live,
            requests: requests::Requests::new(rule),
            outgoing: Outgoing::default(),
            running: Running::default(),
            patience,
            restart,
            told: handover::Told::default(),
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
        self.agent.seen()
    }

    pub(crate) fn shared_thread(&self) -> Arc<Thread> {
        Arc::clone(self.agent.seen())
    }

    pub(crate) fn env(&self) -> &[(String, String)] {
        &self.env
    }

    /// The agent's id of the conversation, which resuming names, once it has one.
    pub fn session_id(&self) -> Option<&str> {
        self.thread().session()
    }

    /// Whether the session is open and takes prompts.
    pub fn is_ready(&self) -> bool {
        self.life.is_open()
    }

    /// Whether the agent's process ended or the session was stopped.
    pub fn is_ended(&self) -> bool {
        self.life.is_over()
    }

    /// Whether the session is being stopped; one whose process ended on its own is still followed, to say why.
    pub(crate) fn is_stopping(&self) -> bool {
        self.life.is_stopping()
    }

    /// The turn that runs, from its prompt, or the checkpoint before it, to its end.
    pub fn turn(&self) -> Option<TurnId> {
        self.running.turn()
    }

    /// How many prompts wait for the turn that runs.
    pub fn queued(&self) -> usize {
        self.outgoing.len()
    }

    /// The end of the last turn that ended.
    pub fn last_end(&self) -> Option<&TurnEnd> {
        self.running.last_end()
    }

    /// Where the event stream stands.
    pub fn stream(&self) -> &StreamState {
        &self.stream
    }

    /// How many subagents and background items run.
    pub fn running_work(&self) -> usize {
        turn::running_work(self.thread())
    }

    /// Whether anything of the session works: a turn, a prompt that waits, a subagent or background item, a
    /// compaction; what the question before quitting and the activity view count (C58, E286).
    pub fn is_working(&self) -> bool {
        !self.is_ended()
            && (!self.running.is_idle()
                || !self.outgoing.is_empty()
                || self.running_work() > 0
                || compacting(self.thread()))
    }

    /// Hands `prompt` over: it goes out once the session takes prompts and no turn runs, after the checkpoint where
    /// one is taken.
    pub fn send(&mut self, prompt: Prompt) -> Result<TurnId, SendError> {
        if self.is_ended() {
            return Err(SendError::Ended);
        }
        if prompt.schema.is_some() && !self.agent.takes_schema() {
            return Err(SendError::NoSchema(self.kind));
        }
        let turn = self.outgoing.enqueue(prompt)?;
        let mut signals = Vec::new();
        self.advance(&mut signals);
        self.publisher.later(signals);
        if self.restart.rests() {
            self.inbox.poke();
        }
        Ok(turn)
    }

    /// Drops the prompts that wait; each of their turns ends as cancelled. How many there were.
    pub fn clear_queue(&mut self) -> usize {
        let dropped = self.drop_waiting();
        let count = dropped.len();
        self.publisher.later(dropped);
        count
    }

    /// Drops the prompts that wait; the ends of their turns.
    fn drop_waiting(&mut self) -> Vec<Signal> {
        let dropped = self.outgoing.clear();
        dropped.into_iter().map(|turn| cancelled(turn, self.thread())).collect()
    }

    /// Stops the subagents and background items that run, where the path can; how many it asked to stop.
    pub fn stop_background(&mut self) -> usize {
        let subagents = (self.thread().subagents().iter())
            .filter(|s| !s.status.is_final())
            .filter_map(|s| s.task_id.clone());
        let background = (self.thread().background().iter())
            .filter(|b| !b.status.is_final() && !b.ambient)
            .map(|b| b.id.clone());
        let tasks: Vec<String> = subagents.chain(background).collect();
        tasks.iter().filter(|task| self.agent.stop_task(task)).count()
    }

    /// Stops the subagent or background item `task` alone; false where the path cannot.
    pub fn stop_task(&mut self, task: &str) -> bool {
        self.agent.stop_task(task)
    }

    /// Switches the session's model while it runs (E184); the path's words where it cannot. Where the agent refuses
    /// later, the session tells it as a failure.
    pub fn set_model(&mut self, model: &str) -> Result<(), AgentError> {
        if self.is_ended() {
            return Err(ended());
        }
        let held = self.restart.hold_model(model);
        if let Some(held) = self.kept(held) {
            return held;
        }
        self.agent.set_model(model)
    }

    /// [`Driver::set_model`] with what the app's own agent takes beside the model's name.
    pub fn pick_model(&mut self, picked: &PickedModel) -> Result<(), AgentError> {
        #[cfg(feature = "own-agent")]
        if let Some(own) = self.own() {
            own.set_model(&picked.model, picked.price, picked.context);
            return Ok(());
        }
        self.set_model(&picked.model)
    }

    /// Switches the session's reasoning effort while it runs, to the provider's own with none, which only the app's own
    /// agent takes; the path's words where it cannot.
    pub fn set_effort(&mut self, effort: Option<&str>) -> Result<(), AgentError> {
        #[cfg(feature = "own-agent")]
        if let Some(own) = self.own() {
            own.set_effort(effort);
            return Ok(());
        }
        let Some(effort) = effort.filter(|_| self.kind.traits().switches_effort) else {
            return Err(AgentError::unsupported("switch of the effort"));
        };
        if self.is_ended() {
            return Err(ended());
        }
        let held = self.restart.hold_effort(effort);
        if let Some(held) = self.kept(held) {
            return held;
        }
        self.handle().ok_or_else(ended)?.set_effort(effort);
        Ok(())
    }

    /// What the agent's own CLI offers, such as the models a view lets the user switch to; `None` on the paths whose
    /// sessions offer their settings as an ACP agent's.
    pub fn offer(&self) -> Option<crate::Offer> {
        self.agent
            .get::<ide_claude::Session>()
            .map(|session| crate::Offer::of_claude(session.capabilities()))
    }

    /// Ends the session and its process; the turn that runs and the prompts that wait end as cancelled.
    pub fn stop(&mut self) {
        if !self.life.stop() {
            return;
        }
        let mut signals = Vec::new();
        if self.restart.give_up() {
            signals.push(Signal::Ended { stderr: String::new() });
        } else {
            self.agent.stop(GRACE);
        }
        self.end_turn(Outcome::Cancelled, &mut signals);
        signals.extend(self.drop_waiting());
        self.publisher.later(signals);
    }

    /// A new subscriber; its first batch, which `take` hands out at once, is the snapshot.
    pub fn subscribe(&mut self) -> SubscriberId {
        self.publisher.subscribe()
    }

    /// What waits for `subscriber`, emptied; `None` for one that unsubscribed.
    pub fn take(&mut self, subscriber: SubscriberId) -> Option<Batch> {
        self.publisher.take(subscriber, self.agent.seen())
    }

    /// Ends `subscriber`'s feed, as its view closes; the session runs on while another subscriber follows it, and
    /// the registry ends it at the flush this asks for once none does.
    pub fn unsubscribe(&mut self, subscriber: SubscriberId) -> bool {
        self.publisher.unsubscribe(subscriber)
    }

    pub fn subscribers(&self) -> usize {
        self.publisher.subscribers()
    }

    /// Takes in what the session and the workers reported since the last flush, on the main thread; the subscribers
    /// whose feed was empty and now holds a batch, which the app tells.
    pub fn flush(&mut self) -> Vec<SubscriberId> {
        let mut pending = self.inbox.take();
        let mut reported = self.agent.take_reports();
        let mut signals = self.publisher.take_held();
        for inbound in pending.inbound.drain(..) {
            self.take_in(inbound, &mut signals);
        }
        for inbound in reported.inbound.drain(..) {
            self.take_reported(inbound, &mut signals);
        }
        pending.changes.add(reported.changes.take());
        self.agent.look();
        self.outgoing.settle(&self.agent);
        self.check_rest(&mut signals);
        if self.restart.rests() {
            return self.publish(&pending.changes.take(), &signals);
        }
        if self.agent.is_ready() && self.life.open() {
            self.restart.opened(&self.agent);
            self.tell_lost();
            signals.push(Signal::Ready);
        }
        (self.requests).decide(self.agent.seen(), &self.agent, &mut signals);
        self.check_turn(&mut signals);
        self.check_stop();
        self.retry(&mut signals);
        self.advance(&mut signals);
        let changes = pending.changes.take();
        self.publish(&changes, &signals)
    }

    fn take_in(&mut self, inbound: Inbound, signals: &mut Vec<Signal>) {
        match inbound {
            Inbound::Capabilities => signals.push(Signal::Capabilities),
            Inbound::Failed { message, kind } => signals.push(Signal::Failed { message, kind }),
            Inbound::Ended { stderr } => {
                self.life.end();
                signals.push(Signal::Ended { stderr });
            }
            Inbound::Gap => {
                if !matches!(self.stream, StreamState::Paused(_)) {
                    self.stream = StreamState::Gap;
                }
                signals.push(Signal::StreamGap);
            }
            Inbound::Resumed => self.resync(),
            Inbound::Resynced(Ok(())) => {
                if self.stream == StreamState::Resyncing {
                    self.stream = StreamState::Live;
                }
                signals.push(Signal::Resynced);
            }
            Inbound::Resynced(Err(error)) => {
                let message = told("reading a conversation again", error);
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

    /// Reads messages, waiting requests and usage from the agent again, as after a gap whose reading failed (C62).
    pub fn resync(&mut self) {
        if self.stream == StreamState::Resyncing || self.is_ended() || self.restart.rests() {
            return;
        }
        let inbox = self.agent.reports().clone();
        self.stream = if self
            .agent
            .resync(Box::new(move |result| inbox.push(Inbound::Resynced(result))))
        {
            StreamState::Resyncing
        } else {
            StreamState::Live
        };
    }

    /// Ends the turn that runs once the session rests after it, or its process is gone.
    fn check_turn(&mut self, signals: &mut Vec<Signal>) {
        let agent = Watched {
            thread: self.agent.seen(),
            works: self.agent.busy() || self.agent.seen().busy(),
            gone: self.life.has_ended() || self.agent.is_ended(),
            unheeded: self.patience.shows_notice(),
        };
        if let Some(outcome) = self.running.outcome(&agent) {
            self.end_turn(outcome, signals);
        }
    }

    fn end_turn(&mut self, outcome: Outcome, signals: &mut Vec<Signal>) {
        let Some((end, sent)) = self.running.end(outcome, self.running_work()) else {
            return;
        };
        if sent && !self.is_ended() && !self.agent.is_ended() && !self.restart.rests() {
            self.outgoing.turn_over(end.turn, self.kind);
        }
        #[cfg(feature = "checkpoints")]
        self.checkpoints.finish(end.turn, end.checkpoint.as_ref());
        signals.push(Signal::TurnEnded(end));
    }

    /// Starts the next prompt that waits, when no turn runs and the session takes prompts. A gap in the stream holds
    /// nothing: only OpenCode's stream breaks off, and OpenCode takes no order, while the user's session goes on and
    /// is reconciled once the stream is back (C62).
    fn advance(&mut self, signals: &mut Vec<Signal>) {
        // A prompt never goes out while the agent compacts, also outside a turn (E286); its end flushes again.
        if !self.running.is_idle() || self.outgoing.is_empty() || !self.is_ready() || compacting(self.thread()) {
            return;
        }
        let Some((turn, prompt)) = self.outgoing.next() else {
            return;
        };
        #[cfg(feature = "checkpoints")]
        let Some(prompt) = self.checkpoint(turn, prompt) else {
            return;
        };
        self.running.begin(turn);
        self.deliver(prompt, signals);
    }

    /// Sends the prompt of the open turn; a session still starting the turn before gets it with the next flush. A
    /// user's prompt whose agent ended meanwhile goes on waiting, as those behind it do.
    fn deliver(&mut self, prompt: Prompt, signals: &mut Vec<Signal>) {
        let Some(turn) = self.running.turn() else { return };
        let for_user = self.for_user();
        if for_user && self.agent.is_ended() {
            return self.running.keep(prompt);
        }
        if !self.outgoing.may_go(turn, &self.agent) {
            return self.running.keep_for_later(prompt, &self.inbox);
        }
        let since = turn::last_entry(&self.agent.snapshot());
        let sent = match self.agent.send(prompt.message.clone(), prompt.schema.clone()) {
            Err(error) if error.is_busy() => return self.running.keep_for_later(prompt, &self.inbox),
            Err(_) if for_user && self.agent.is_ended() => return self.running.keep(prompt),
            Ok(id) => Ok(id),
            Err(error) => Err(Explained(told("sending a prompt", error))),
        };
        if self.running.sent(since, self.agent.works()) {
            signals.push(Signal::TurnStarted(turn));
        }
        signals.push(Signal::Delivered {
            turn,
            sent: sent.clone(),
            #[cfg(feature = "checkpoints")]
            checkpoint: self.running.checkpoint(),
        });
        match sent {
            Ok(_) => self.outgoing.sent(turn, &self.agent),
            Err(Explained(message)) => self.end_turn(Outcome::Failed(message), signals),
        }
    }

    /// Sends a prompt again that the session was not ready to take.
    fn retry(&mut self, signals: &mut Vec<Signal>) {
        if let Some(prompt) = self.running.take_retry() {
            self.deliver(prompt, signals);
        }
    }

    /// Where the prompt of `turn` stands.
    pub fn delivery(&self, turn: TurnId) -> Delivery {
        self.outgoing.delivery(turn)
    }

    /// The turn the message the last [`Driver::steer`] sent is known by.
    pub fn steered(&self) -> Option<TurnId> {
        self.outgoing.steered()
    }

    /// Has `gate` asked before each prompt goes to the agent, at once or after it waited.
    pub fn gate_prompts(&mut self, gate: Gate) {
        self.outgoing.set_gate(gate);
    }

    /// The turn the next prompt is known by, whichever call hands it over.
    pub fn upcoming_turn(&self) -> TurnId {
        self.outgoing.upcoming()
    }

    /// What the agent showed of the prompt of `turn`; `None` while it was not handed over, or is no longer remembered.
    pub fn acceptance(&self, turn: TurnId) -> Option<Acceptance> {
        self.outgoing.acceptance(turn)
    }

    /// A new id for a prompt, for [`UserMessage::go_as`], on a path whose agent keeps it in its record.
    pub fn prompt_id(&self) -> Option<String> {
        self.agent.prompt_id()
    }

    /// Takes the prompt of `turn` back while it did not go to the agent yet, as one whose caller could not keep it;
    /// its delivery then reads cancelled, and no signal tells of it, since the caller hears of it through its own
    /// answer.
    pub fn withdraw(&mut self, turn: TurnId) -> Option<Prompt> {
        let prompt = match self.outgoing.withdraw(turn) {
            Some(prompt) => prompt,
            None => {
                #[cfg(feature = "checkpoints")]
                let checkpoint = self.running.checkpoint();
                let prompt = self.running.withdraw(turn)?;
                #[cfg(feature = "checkpoints")]
                self.checkpoints.finish(turn, checkpoint.as_ref());
                self.inbox.poke();
                prompt
            }
        };
        self.outgoing.withdrawn(turn, &self.agent);
        Some(prompt)
    }

    /// Lays `updates` of the app's own into the thread, such as a notice, which stays when the agent opens the
    /// conversation again.
    pub fn tell(&mut self, updates: Vec<Update>) {
        if !self.life.has_opened() {
            self.told.keep(&updates);
        }
        self.agent.tell(updates);
        self.inbox.poke();
    }

    /// Lays the notices told before the agent was ready into the thread again where its history replaced them.
    fn tell_lost(&mut self) {
        let lost = self.told.lost(&self.agent.snapshot());
        if !lost.is_empty() {
            self.agent.tell(lost);
            self.inbox.poke();
        }
    }

    /// Changes with every start of the driver, also of a released session that starts again.
    pub fn generation(&self) -> u64 {
        self.publisher.generation()
    }

    /// The subscriber taken under `key`, made now unless it is there; a repeated key starts its feed again from the
    /// snapshot instead of adding a second subscriber (E428).
    pub(crate) fn subscribe_as(&mut self, key: &str) -> SubscriberId {
        self.publisher.subscribe_as(key)
    }

    /// What waits for `subscriber`, emptied, for a copy in another process, with only the additions to the texts that
    /// copy holds (E462); the `whole` thread for a copy that missed a batch. `None` for one that unsubscribed.
    pub(crate) fn take_grown(&mut self, subscriber: SubscriberId, whole: bool) -> Option<Marked> {
        self.publisher.take_grown(subscriber, whole, self.agent.seen())
    }

    /// Hands `changes` and `signals` to the subscribers, noting what they say about the prompts first.
    pub(crate) fn publish(&mut self, changes: &[ide_thread::Change], signals: &[Signal]) -> Vec<SubscriberId> {
        self.outgoing.hear(signals);
        self.publisher.publish(changes, signals)
    }

    /// Whether the session works for the user rather than an order; without orders, always.
    fn for_user(&self) -> bool {
        #[cfg(feature = "orders")]
        return self.order.is_none();
        #[cfg(not(feature = "orders"))]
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
