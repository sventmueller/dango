//! What an AI tab holds and decides without AppKit (E98): its session, the queue, the picks of model, effort and
//! mode, the checkpoints of its turns, and how sending moves them.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use ide_core::explain::Explained;
use ide_session::{Offer, PlanAnswer};

use crate::checkpoint::Checkpoint;
use ide_thread::{Attachment, Change, Entry, Lane, Status, Thread, UserMessage};
use splat_i18n::{t, tf};

use super::source::{Problem, Resume, Source};
use crate::fork::Fork;
#[cfg(feature = "own-agent")]
use ide_agent::ModelChoice;
use ide_session::agents::Agent;
use outgoing::{Held, Outgoing};

/// What an AI tab holds besides its views: its session, the turn in flight, the user's picks and what the next
/// message takes along.
pub struct State {
    run: Run,
    thread: Arc<Thread>,
    problem: Option<Problem>,
    custom_title: Option<String>,
    queue: Vec<UserMessage>,
    sandbox: bool,
    /// Whether the user connected the thread to Remote Control or ended it; `None` follows their Claude settings.
    remote: Option<bool>,
    picks: Picks,
    bookmarked: bool,
    resume: Option<Resume>,
    /// The checkpoint taken before each user message, by the CLI's id for the message.
    checkpoints: HashMap<String, Checkpoint>,
    turn: Turn,
    rewind: Rewind,
    /// The editor's selection, offered as context while the composer has the focus.
    offer: Option<Attachment>,
    commands: commands::Commands,
    /// The changes of model, effort and mode asked of the session and not confirmed yet.
    asks: settings::Asks,
    /// Changes the session confirmed as it started, until the tab keeps them.
    confirmed: Vec<(settings::Setting, String)>,
    /// The prompts handed to the session whose going out is not settled yet.
    in_flight: Vec<outbox::Pending>,
    /// The commands of those that go out only once the outbox on the disk holds them.
    held: Vec<String>,
    /// The messages the user sent whose files or page are still read.
    pub arriving: arriving::Arriving,
}

/// The tab's session, with what the tab knows of its agent beyond it.
struct Run {
    source: Source,
    known: Known,
}

/// What the tab learned of its agent or was given for it, by the agent it runs; it outlasts the session, which starts
/// again with it.
enum Known {
    /// What the CLI offers.
    Claude(Offer),
    /// What the agent and its session offer, once they said.
    Acp(Option<ide_thread::Capabilities>),
    /// The endpoint and model of the own agent's session.
    #[cfg(feature = "own-agent")]
    Own(Option<ModelChoice>),
}

/// The model, effort and mode the user picked, which the session starts with.
pub struct Picks {
    mode: String,
    model: Option<String>,
    effort: Option<String>,
    /// Which of the user's last picks for its agent still go onto the session, as it offers them.
    applying: settings::Applying,
}

impl Picks {
    pub fn mode(&self) -> &str {
        &self.mode
    }

    pub fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    pub fn effort(&self) -> Option<&str> {
        self.effort.as_deref()
    }
}

/// The turn in flight: how the session stands, the prompt on its way and the checkpoint taken before it.
struct Turn {
    status: Status,
    outgoing: Outgoing,
    /// When the last message went out, which the stop button waits a moment after.
    sent_at: Option<Instant>,
    checkpoint: Option<Checkpoint>,
    /// The user asked the agent to compact, which has not shown yet that it does.
    compact_asked: bool,
}

/// The rewind the session started with, until the agent accepted it.
#[derive(Default)]
struct Rewind {
    fork: Option<Fork>,
    /// The prompt sent last, which goes out again when the agent refuses the rewind.
    last_sent: Option<UserMessage>,
    /// The agent cuts its stored thread now, after which the session starts again.
    reverting: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SandboxLook {
    pub(crate) symbol: &'static str,
    /// Green while the sandbox is on, grey while it is off.
    pub(crate) on: bool,
    pub(crate) tip: &'static str,
}

impl SandboxLook {
    pub fn symbol(&self) -> &'static str {
        self.symbol
    }

    pub fn on(&self) -> bool {
        self.on
    }

    pub fn tip(&self) -> &'static str {
        self.tip
    }
}

impl State {
    /// The state of a tab running `agent` before its session starts, with the user's last picks for the agent.
    pub fn new(agent: &Agent, source: Source, thread: Arc<Thread>, choice: crate::AgentChoice) -> State {
        let known = match agent {
            Agent::Claude => Known::Claude(Offer::default()),
            Agent::Codex | Agent::OpenCode | Agent::Acp(_) => Known::Acp(None),
            #[cfg(feature = "own-agent")]
            Agent::Own => Known::Own(None),
            #[cfg(not(feature = "own-agent"))]
            #[expect(
                clippy::allow_attributes,
                reason = "only ide-session's feature `own-agent`, which another crate may turn on, makes it reachable"
            )]
            #[allow(unreachable_patterns, reason = "the own agent, which this build does not offer")]
            _ => Known::Acp(None),
        };
        State {
            run: Run { source, known },
            thread,
            problem: None,
            custom_title: None,
            queue: Vec::new(),
            sandbox: false,
            remote: choice.remote,
            picks: Picks {
                mode: choice.mode.unwrap_or_else(|| "default".into()),
                model: choice.model,
                effort: choice.effort,
                applying: settings::Applying::default(),
            },
            bookmarked: false,
            resume: None,
            checkpoints: HashMap::new(),
            turn: Turn {
                status: Status::Idle,
                outgoing: Outgoing::default(),
                sent_at: None,
                checkpoint: None,
                compact_asked: false,
            },
            rewind: Rewind::default(),
            offer: None,
            commands: commands::Commands::default(),
            asks: settings::Asks::default(),
            confirmed: Vec::new(),
            in_flight: Vec::new(),
            held: Vec::new(),
            arriving: arriving::Arriving::default(),
        }
    }

    /// The session's title: the user's, else the agent's, else the first line of the first message, else `untitled`.
    pub fn title(&self, untitled: &str) -> String {
        let first_message = || {
            self.thread.entries(&Lane::Main).iter().find_map(|e| match &e.kind {
                ide_thread::EntryKind::UserMessage(m) => {
                    Some(ide_thread::title_from(&m.text)).filter(|t| !t.is_empty())
                }
                _ => None,
            })
        };
        self.custom_title
            .clone()
            .filter(|t| !t.is_empty())
            .or_else(|| Some(self.thread.title().to_string()).filter(|t| !t.is_empty()))
            .or_else(first_message)
            .unwrap_or_else(|| untitled.to_string())
    }

    /// Takes the first queued message off the queue, once the session rests and nothing else is on its way.
    pub fn next_queued(&mut self) -> Option<UserMessage> {
        if self.running() || self.rewind.reverting || !self.run.source.is_live() || self.queue.is_empty() {
            return None;
        }
        self.commands.left(0);
        Some(self.queue.remove(0))
    }

    /// Takes in what the tab opens with: the past session `resume`, and whether the user bookmarked the thread.
    pub fn opened(&mut self, resume: Option<Resume>, bookmarked: bool) {
        self.custom_title = resume.as_ref().and_then(|r| r.title.clone());
        self.bookmarked = bookmarked;
        self.resume = resume;
    }

    pub fn thread(&self) -> &Arc<Thread> {
        &self.thread
    }

    /// The past session the tab continues.
    pub fn resume(&self) -> Option<&Resume> {
        self.resume.as_ref()
    }

    pub fn custom_title(&self) -> Option<&str> {
        self.custom_title.as_deref()
    }

    pub fn set_custom_title(&mut self, title: String) {
        self.custom_title = Some(title);
    }

    pub fn bookmarked(&self) -> bool {
        self.bookmarked
    }

    pub fn set_bookmarked(&mut self, on: bool) {
        self.bookmarked = on;
    }

    /// Bookmarks the thread or takes the bookmark off; whether it is bookmarked now.
    pub fn toggle_bookmark(&mut self) -> bool {
        self.bookmarked = !self.bookmarked;
        self.bookmarked
    }

    pub fn sandbox(&self) -> bool {
        self.sandbox
    }

    /// Switches the sandbox on or off; whether it is on now.
    pub fn toggle_sandbox(&mut self) -> bool {
        self.sandbox = !self.sandbox;
        self.sandbox
    }

    pub fn remote(&self) -> Option<bool> {
        self.remote
    }

    pub fn set_remote(&mut self, on: bool) {
        self.remote = Some(on);
    }

    pub fn problem_mut(&mut self) -> &mut Option<Problem> {
        &mut self.problem
    }

    pub fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
    }

    pub fn set_problem(&mut self, problem: Option<Problem>) {
        self.problem = problem;
    }

    pub fn queue(&self) -> &[UserMessage] {
        &self.queue
    }

    /// Has `message` go out before what waits.
    pub fn enqueue_first(&mut self, message: UserMessage) {
        self.commands.put_before(1);
        self.queue.insert(0, message);
    }

    pub fn enqueue(&mut self, message: UserMessage) {
        self.commands.joined(self.queue.len());
        self.queue.push(message);
    }

    pub fn offer(&self) -> Option<&Attachment> {
        self.offer.as_ref()
    }

    /// Offers the editor's selection `offer`, unless the next message takes it along already among `attached`;
    /// whether the offer changed.
    pub fn offer_selection(&mut self, offer: Option<Attachment>, attached: &[Attachment]) -> bool {
        let offer = offer.filter(|o| !attached.contains(o));
        let changed = self.offer != offer;
        self.offer = offer;
        changed
    }

    pub fn take_offer(&mut self) -> Option<Attachment> {
        self.offer.take()
    }

    pub fn checkpoints(&self) -> &HashMap<String, Checkpoint> {
        &self.checkpoints
    }

    pub fn source(&self) -> &Source {
        &self.run.source
    }

    /// Notes that the session is being started; the session the tab ran until now, as `end` takes it off.
    #[must_use = "the registry runs the session the tab ran until now until the caller ends it"]
    pub fn start(&mut self) -> Source {
        let before = self.end();
        self.run.source = Source::Starting(ide_core::Cancel::new());
        self.problem = None;
        self.picks.applying.restart();
        self.asks.restarting();
        before
    }

    /// Notes that `source` runs the session now; the one it replaces, which a start that overtook this one began.
    #[must_use = "the registry runs the replaced session until the caller ends it"]
    pub fn started(&mut self, source: Source) -> Source {
        self.problem = None;
        std::mem::replace(&mut self.run.source, source)
    }

    /// Notes that the session did not start, for `problem`; the one it replaces, which a start that overtook this
    /// one began.
    #[must_use = "the registry runs the replaced session until the caller ends it"]
    pub fn failed(&mut self, problem: Problem) -> Source {
        self.problem = Some(problem);
        std::mem::replace(&mut self.run.source, Source::Idle)
    }

    /// Takes the session off the tab, for the caller to end it; a message its driver still held before its checkpoint
    /// goes back to the head of the queue, for the next session, as does one that waits for the disk. No turn, subagent or
    /// background command runs and no request waits without a session, also where its end never came, as when the server
    /// that ran it stopped.
    pub fn end(&mut self) -> Source {
        self.rewind.reverting = false;
        self.requeue_held();
        let held = self.turn.outgoing.take_back();
        self.commands.put_before(held.len());
        for (place, held) in held.iter().enumerate() {
            self.commands.back(&held.once, place);
        }
        self.queue.splice(0..0, held.into_iter().map(|held| held.message));
        if self.thread.status() != Status::Idle || ide_agent_host::finish::delegates(&self.thread) {
            let mut updates = self.thread.unfinished(std::time::SystemTime::now());
            updates.retain(|update| {
                use ide_thread::Update;
                matches!(
                    update,
                    Update::Subagent(_) | Update::BackgroundItem(_) | Update::Resolve { .. } | Update::Status(_)
                )
            });
            Arc::make_mut(&mut self.thread).apply_all(updates);
        }
        self.turn.status = Status::Idle;
        self.turn.compact_asked = false;
        std::mem::replace(&mut self.run.source, Source::Idle)
    }

    /// Takes in what the session says it offers.
    pub fn learn(&mut self) {
        match &mut self.run.known {
            Known::Claude(caps) => {
                if let Some(learned) = self.run.source.capabilities() {
                    crate::host::host().learned_models(ide_session::agents::CLAUDE, &learned.models);
                    *caps = learned;
                    self.session_started();
                }
            }
            Known::Acp(caps) => {
                if let Some(learned) = self.run.source.acp_capabilities() {
                    *caps = Some(learned);
                }
            }
            #[cfg(feature = "own-agent")]
            Known::Own(_) => {}
        }
    }

    /// What the CLI offers, in a Claude tab.
    pub fn claude_caps(&self) -> Option<&Offer> {
        match &self.run.known {
            Known::Claude(caps) => Some(caps),
            _ => None,
        }
    }

    /// What the ACP agent offers, in an ACP tab once it said.
    pub fn acp_caps(&self) -> Option<&ide_thread::Capabilities> {
        match &self.run.known {
            Known::Acp(caps) => caps.as_ref(),
            _ => None,
        }
    }

    /// The endpoint and model of the own agent's session.
    #[cfg(feature = "own-agent")]
    pub fn own_choice(&self) -> Option<&ModelChoice> {
        match &self.run.known {
            Known::Own(choice) => choice.as_ref(),
            _ => None,
        }
    }

    /// Picks the endpoint and model the own agent's session runs with; other agents have none.
    #[cfg(feature = "own-agent")]
    pub fn pick_own(&mut self, picked: Option<ModelChoice>) {
        if let Known::Own(choice) = &mut self.run.known {
            *choice = picked;
        }
    }

    /// Answers a plan; what a recording played for the self-test changed.
    pub fn answer_plan(&mut self, request: &str, answer: PlanAnswer) -> Result<Vec<Change>, Explained> {
        self.run.source.answer_plan(request, answer)
    }

    pub fn picks(&self) -> &Picks {
        &self.picks
    }

    /// The user's pick, which wins over the pick of the agent's last session still to be put on this one.
    pub fn pick_model(&mut self, model: String) {
        self.picks.model = Some(model);
        self.picks.applying.done(settings::Setting::Model);
    }

    pub fn pick_effort(&mut self, level: String) {
        self.picks.effort = Some(level);
        self.picks.applying.done(settings::Setting::Effort);
    }

    pub fn pick_mode(&mut self, mode: String) {
        self.picks.mode = mode;
        self.picks.applying.done(settings::Setting::Mode);
    }

    /// What the ACP agent offers, with the settings whose last pick still goes onto its session; none while it offers
    /// no mode or option, or every pick holds.
    pub fn apply_picks(&self) -> Option<(ide_thread::Capabilities, Vec<settings::Setting>)> {
        let caps = self
            .acp_caps()
            .filter(|caps| !caps.modes.is_empty() || !caps.options.is_empty())?;
        let open = self.picks.applying.open();
        (!open.is_empty()).then(|| (caps.clone(), open))
    }

    /// Notes how putting the last pick of `setting` on the session went: it holds, or it is tried again.
    pub fn pick_applied(&mut self, setting: settings::Setting, holds: bool) {
        if holds {
            self.picks.applying.done(setting);
        } else {
            self.picks.applying.failed(setting);
        }
    }

    pub fn status(&self) -> Status {
        self.turn.status
    }

    /// Whether a checkpoint is being taken before a prompt goes out.
    pub fn is_sending(&self) -> bool {
        self.turn.outgoing.is_sending()
    }

    pub fn sent_at(&self) -> Option<Instant> {
        self.turn.sent_at
    }

    /// The rewind the session starts with, until the agent accepted it.
    pub fn fork(&self) -> Option<&Fork> {
        self.rewind.fork.as_ref()
    }

    /// Takes in the thread as the session reports it, with its status.
    pub fn absorbed(&mut self, thread: Arc<Thread>) {
        self.turn.status = thread.status();
        self.turn.compact_asked &= thread.activity() != Some(ide_thread::Activity::Compacting);
        self.thread = thread;
    }

    /// Notes that a checkpoint is being taken before a prompt goes out.
    pub fn begin_send(&mut self) {
        self.turn.outgoing.begin();
    }

    /// Notes that the registry's driver took `message` under `once`, which begins `turn` once its checkpoint is taken.
    pub fn handed_over(&mut self, turn: ide_session::TurnId, message: UserMessage, once: String) {
        self.turn.outgoing.hold(Held {
            turn,
            message,
            once,
            blocks: true,
        });
    }

    /// As [`State::handed_over`] for a message sent again under its id, which holds up no later one.
    pub fn handed_again(&mut self, turn: ide_session::TurnId, message: UserMessage, once: String) {
        self.turn.outgoing.hold(Held {
            turn,
            message,
            once,
            blocks: false,
        });
    }

    /// The turns whose messages the registry's driver holds before they go out, oldest first.
    pub fn handed_turns(&self) -> Vec<ide_session::TurnId> {
        self.turn.outgoing.held().iter().map(|held| held.turn).collect()
    }

    /// The message that began `turn` and went out now, which the driver took from the tab, and the id it went under.
    pub fn take_handed(&mut self, turn: ide_session::TurnId) -> Option<(UserMessage, String)> {
        let held = self.turn.outgoing.take(turn)?;
        Some((held.message, held.once))
    }

    /// Notes that `message`, which the tab just sent, goes out now that its checkpoint is taken.
    pub fn delivering(&mut self, message: &UserMessage) {
        self.turn.outgoing.settle();
        self.going_out(message);
    }

    /// As [`State::delivering`] for a message the driver held or that was sent again, beside which another may be on
    /// its way.
    pub fn going_out(&mut self, message: &UserMessage) {
        // A refusal comes with the result of the first prompt on the rewound session, so by the second the rewind
        // holds.
        if self.rewind.fork.as_ref().is_some_and(|f| f.prompted) {
            self.rewind.fork = None;
        } else if let Some(fork) = self.rewind.fork.as_mut() {
            fork.prompted = true;
        }
        self.rewind.last_sent = Some(message.clone());
    }

    /// The commands of the iPhone that sent the tab's messages.
    pub fn commands(&self) -> &commands::Commands {
        &self.commands
    }

    pub fn commands_mut(&mut self) -> &mut commands::Commands {
        &mut self.commands
    }

    /// Notes that the message went out now with `checkpoint` taken before it; `id` is the message's id, the agent's
    /// or the app's own.
    #[cfg_attr(
        not(feature = "checkpoints"),
        expect(unreachable_code, reason = "without the feature no checkpoint exists")
    )]
    pub fn sent(&mut self, id: Option<String>, checkpoint: Option<Checkpoint>) {
        if let Some(checkpoint) = checkpoint {
            if let Some(id) = id {
                self.checkpoints.insert(id, checkpoint.clone());
            }
            self.turn.checkpoint = Some(checkpoint);
        }
        self.turn.sent_at = Some(Instant::now());
    }

    /// Takes the checkpoint of the turn that just ended.
    pub fn turn_ended(&mut self) -> Option<Checkpoint> {
        self.turn.checkpoint.take()
    }

    /// Puts `finished` in place of the kept checkpoints whose commit is `started`.
    #[cfg(feature = "checkpoints")]
    pub fn checkpoint_finished(&mut self, started: &ide_git::CommitId, finished: &Checkpoint) {
        for kept in self.checkpoints.values_mut() {
            if kept.commit == *started {
                *kept = finished.clone();
            }
        }
    }

    /// Goes on with `kept`, the thread before a prompt, until the agent accepts `fork`.
    pub fn rewound(&mut self, kept: Thread, fork: Fork) {
        self.restart_with(kept);
        self.resume = None;
        self.rewind.fork = Some(fork);
    }

    /// Takes the rewind the agent refused, with the prompt that met the refusal.
    pub fn take_refused_rewind(&mut self) -> (Option<Fork>, Option<UserMessage>) {
        (self.rewind.fork.take(), self.rewind.last_sent.take())
    }

    /// Goes back to `before`, the thread of a refused rewind, with `message` first in the queue.
    pub fn rewind_undone(&mut self, before: Thread, message: Option<UserMessage>) {
        self.restart_with(before);
        if let Some(message) = message {
            self.commands.put_before(1);
            self.queue.insert(0, message);
        }
    }

    fn restart_with(&mut self, thread: Thread) {
        self.thread = Arc::new(thread);
        self.turn.status = Status::Idle;
        self.turn.checkpoint = None;
    }

    pub fn remove_queued(&mut self, index: usize) {
        if index < self.queue.len() {
            self.commands.left(index);
            // Whoever sent it heard that it was queued.
            drop(self.commands.dispatched());
            self.queue.remove(index);
        }
    }

    /// Whether a turn runs, the agent compacts or a prompt is on its way, so the send button stops instead and
    /// messages wait.
    pub fn running(&self) -> bool {
        self.busy() || self.is_sending()
    }

    /// Whether the agent works: a turn, or a compaction also outside one, from the moment the user asked for it.
    pub fn busy(&self) -> bool {
        self.turn.status != Status::Idle || self.thread.busy() || self.turn.compact_asked
    }

    /// Whether the agent compacts, or was asked to and has not shown it yet.
    pub fn compacting(&self) -> bool {
        self.thread.activity() == Some(ide_thread::Activity::Compacting) || self.turn.compact_asked
    }

    /// Notes that the user asked the agent to compact, or that the agent answered the ask without compacting.
    pub fn set_compact_asked(&mut self, asked: bool) {
        self.turn.compact_asked = asked;
    }

    /// What the empty composer says.
    pub fn placeholder(&self) -> &'static str {
        if self.is_sending() {
            t("Sicherungspunkt wird angelegt …")
        } else {
            t("⌘Esc zum Fokussieren oder Verlassen")
        }
    }

    /// The model pill of a Claude session: the model as people say it, with the effort if one is set.
    pub fn model_pill(&self) -> String {
        let model_id = self
            .thread
            .model()
            .map(str::to_string)
            .or_else(|| self.picks.model.clone());
        let model = model_id
            .as_deref()
            .map(|id| {
                self.claude_caps()
                    .and_then(|caps| caps.models.iter().find(|m| m.value == id))
                    .map_or_else(|| model_name(id), |m| m.name.clone())
            })
            .unwrap_or_else(|| t("Standardmodell").to_string());
        let effort = self
            .thread
            .effort()
            .map(str::to_string)
            .or_else(|| self.picks.effort.clone());
        match effort {
            Some(effort) => tf("{} · {}", &[&model, &effort_name(&effort)]),
            None => model,
        }
    }

    /// The mode a Claude session runs in, as the composer's modes name it.
    pub fn mode_id(&self) -> String {
        // An order's session takes its mode from the order, whatever the user picked last.
        if self.run.source.driven().is_none() && crate::plan_plus::active(&self.picks.mode, &self.thread) {
            return crate::plan_plus::PLAN_PLUS.to_string();
        }
        match self.thread.mode().unwrap_or(&self.picks.mode) {
            "manual" => "default".to_string(),
            mode => mode.to_string(),
        }
    }

    /// The mode pill of a Claude session: its title and symbol; a change the session has not confirmed yet shows as
    /// the mode asked for, with an ellipsis.
    pub fn mode_pill(&self) -> (String, &'static str) {
        let waiting = self.asks.waiting(settings::Setting::Mode);
        let mode_id = waiting.map_or_else(|| self.mode_id(), str::to_string);
        let (title, symbol) = modes()
            .iter()
            .find(|(id, _, _)| *id == mode_id)
            .map_or((mode_id.clone(), "hand.raised"), |(_, title, symbol)| {
                ((*title).to_string(), *symbol)
            });
        match waiting {
            Some(_) => (tf("{} …", &[&title]), symbol),
            None => (title, symbol),
        }
    }

    pub fn sandbox_look(&self) -> SandboxLook {
        if self.sandbox {
            SandboxLook {
                symbol: "checkmark.shield.fill",
                on: true,
                tip: t("Sandbox an: Shell-Befehle laufen abgeschirmt; Datei- und Webwerkzeuge nicht"),
            }
        } else {
            SandboxLook {
                symbol: "shield.slash",
                on: false,
                tip: t("Sandbox aus: Shell-Befehle laufen ohne Abschirmung"),
            }
        }
    }
}

/// The modes of the CLI's permission prompt, with how the composer names them.
pub fn modes() -> [(&'static str, &'static str, &'static str); 6] {
    ide_session::modes::claude_table()
}

pub use ide_session::words::effort_name;

/// A model's id as people say it: `claude-opus-5-5` as `Opus 5.5`.
pub fn model_name(id: &str) -> String {
    let id = id.split('[').next().unwrap_or(id);
    let rest = id.strip_prefix("claude-").unwrap_or(id);
    let mut parts = rest.split('-').filter(|p| p.len() < 8);
    let Some(family) = parts.next() else {
        return id.to_string();
    };
    let mut name: String = family
        .chars()
        .enumerate()
        .map(|(n, c)| if n == 0 { c.to_ascii_uppercase() } else { c })
        .collect();
    let version: Vec<&str> = parts.collect();
    if !version.is_empty() {
        name.push(' ');
        name.push_str(&version.join("."));
    }
    name
}

/// The entry numbered `id` in any lane of `thread`.
pub fn find_entry(thread: &Thread, id: u64) -> Option<Arc<Entry>> {
    let lanes = std::iter::once(Lane::Main).chain(thread.subagents().iter().map(|s| Lane::Subagent(s.key.clone())));
    for lane in lanes {
        if let Some(entry) = thread.entries(&lane).iter().find(|e| e.id.get() == id) {
            return Some(entry.clone());
        }
    }
    None
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

#[cfg(test)]
mod tests;

pub mod arriving;
pub mod commands;
pub mod keeping;
pub mod outbox;
mod outgoing;
pub mod restart;
pub mod settings;
