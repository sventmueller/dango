//! Stopping the turn that runs, also of an agent that does not react: the session says so after a while, and a
//! further stop then ends the agent alone. The session goes on with its thread and the prompts that wait, and the next
//! prompt starts the agent again with the conversation it had.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ide_agent_core::{AgentError, FailureKind};
use ide_core::explain::Explained;
use ide_core::timer::{self, Clock};
use ide_process::Supervisor;
use ide_thread::{Capabilities, Category, Change, EntryKind, InfoLevel, Lane, Notice, OptionValue, Thread, Update};

use super::{Driver, Phase, StreamState};
use crate::backend::{Backend, GRACE};
use crate::feed::Signal;
use crate::id::TurnId;
use crate::inbox::{Inbound, Inbox};
use crate::launch::{Launch, PathKind};
use crate::turn::Outcome;
use crate::words;

/// How long an agent gets to stop its turn before the session tells that it does not react.
const PATIENCE: Duration = Duration::from_secs(10);

/// How long the session waits for an ended agent's process: longer than the supervisor takes for all its signals.
const GONE_AFTER: Duration = Duration::from_secs(4 * GRACE.as_secs());

/// Asked right before the agent starts again: whether its folder is trusted now, or the words for why nobody can tell.
pub type TrustGate = Box<dyn FnMut() -> Result<bool, Explained> + Send>;

/// What the driver keeps to end an agent that does not react and to start it again.
pub(super) struct Stopping {
    /// The launch that starts the agent again; `None` where no process runs it.
    again: Option<Launch>,
    trust: Option<TrustGate>,
    supervisor: Supervisor,
    clock: Arc<dyn Clock>,
    asked: Option<Asked>,
    /// How many notices were told, which names each.
    told: u64,
    rest: Option<Rest>,
    /// Whether the agent started again and has not opened the session yet.
    resuming: bool,
    /// What the user chose, kept from the ended agent until the next one has it.
    settings: Option<Capabilities>,
    model: Option<String>,
    effort: Option<String>,
}

impl Stopping {
    /// Takes in the folder's trust as it is now, which only ever lowers the one the session started with.
    fn is_trusted(&mut self) -> Result<bool, Explained> {
        let trusted = self.trust.as_mut().map_or(Ok(true), |gate| gate())?;
        if let Some(again) = self.again.as_mut().filter(|_| !trusted) {
            again.trusted = false;
        }
        Ok(trusted)
    }
}

/// How a session ends whose agent could not start again as `message` says.
fn not_resumed(message: String) -> [Signal; 2] {
    [
        Signal::Failed {
            message,
            kind: FailureKind::Other,
        },
        Signal::Ended { stderr: String::new() },
    ]
}

/// The first stop the agent has not followed yet.
struct Asked {
    at: Instant,
    /// The turn it concerns; `None` for one the agent began by itself.
    turn: Option<TurnId>,
    /// The key of the notice that tells the agent does not react, once it is shown.
    notice: Option<String>,
}

/// Where an agent the user ended stands.
enum Rest {
    /// Its process is being stopped.
    Ending {
        until: Instant,
        gone: bool,
        /// The key of the notice that told of it.
        notice: String,
        goes_on: bool,
    },
    /// It is gone; the next prompt starts it again.
    Asleep,
}

impl Stopping {
    pub(super) fn new(again: Option<Launch>, supervisor: Supervisor, clock: Arc<dyn Clock>) -> Stopping {
        Stopping {
            again,
            trust: None,
            supervisor,
            clock,
            asked: None,
            told: 0,
            rest: None,
            resuming: false,
            settings: None,
            model: None,
            effort: None,
        }
    }

    /// Whether the user ended the agent and no other runs yet.
    pub(super) fn rests(&self) -> bool {
        self.rest.is_some()
    }

    /// Whether no agent takes calls at the moment, but one will.
    pub(super) fn holds(&self) -> bool {
        self.rests() || self.resuming
    }

    /// Whether the notice that the agent does not react is shown.
    pub(super) fn shows_notice(&self) -> bool {
        self.asked.as_ref().is_some_and(|asked| asked.notice.is_some())
    }

    /// Forgets the first stop and takes back its notice.
    fn forget(&mut self, backend: &Backend) {
        if let Some(key) = self.asked.take().and_then(|asked| asked.notice) {
            backend.tell(vec![Update::Remove { key }]);
        }
    }

    /// Gives up starting the agent again, as the session ends; whether its process is gone already, whose end no event
    /// tells any more.
    pub(super) fn give_up(&mut self) -> bool {
        matches!(self.rest.take(), Some(Rest::Asleep | Rest::Ending { gone: true, .. }))
    }

    /// Hands the agent that started again what the user chose before, where its start did not take it.
    pub(super) fn resumed(&mut self, backend: &Backend) {
        self.resuming = false;
        let (Some(wanted), Some(caps)) = (self.settings.take(), backend.settings()) else {
            return;
        };
        let mut refused = Vec::new();
        for (option, value) in differing(&wanted, &caps) {
            refused.push(match value {
                OptionValue::Select { current, .. } => backend.set_option(&option, &current),
                OptionValue::Bool(on) => set_flag(backend, &option, on),
                OptionValue::Unknown(_) => continue,
            });
        }
        if let Some(mode) = wanted.mode.filter(|mode| caps.mode.as_ref() != Some(mode))
            && caps.modes.iter().any(|offered| offered.id == mode)
        {
            refused.push(backend.set_mode(&mode));
        }
        for error in refused.into_iter().filter_map(Result::err) {
            ide_core::diag::report("an agent that started again did not take a setting", error);
        }
    }

    /// The settings of an agent that rests, as the user last chose them.
    pub(super) fn held_settings(&self) -> Option<&Capabilities> {
        self.settings.as_ref().filter(|_| self.holds())
    }

    /// Keeps the mode `mode` for the agent that rests and returns what shows it; `None` where one runs and takes it
    /// itself.
    pub(super) fn hold_mode(&mut self, mode: &str) -> Option<Result<Vec<Update>, AgentError>> {
        self.held_settings()?;
        let caps = self.settings.as_mut()?;
        if !caps.modes.iter().any(|offered| offered.id == mode) {
            return Some(Err(AgentError::unsupported("mode of this name")));
        }
        caps.mode = Some(mode.to_owned());
        Some(Ok(vec![Update::Mode(mode.to_owned())]))
    }

    /// Keeps the setting `option` at `value`, as [`Stopping::hold_mode`] keeps the mode.
    pub(super) fn hold_option(&mut self, option: &str, value: &str) -> Option<Result<Vec<Update>, AgentError>> {
        self.held_settings()?;
        let caps = self.settings.as_mut()?;
        if option == "mode" && !caps.options.iter().any(|known| known.id == option) {
            return self.hold_mode(value);
        }
        let Some(known) = caps.options.iter_mut().find(|known| known.id == option) else {
            return Some(Err(AgentError::unsupported("setting of this name")));
        };
        match &mut known.value {
            OptionValue::Select { current, choices } if choices.iter().any(|choice| choice.value == value) => {
                value.clone_into(current);
            }
            OptionValue::Select { .. } => return Some(Err(AgentError::unsupported("choice of this name"))),
            OptionValue::Bool(on) => *on = value == "true",
            OptionValue::Unknown(_) => return Some(Err(AgentError::unsupported("setting of this name"))),
        }
        Some(Ok(match known.category {
            Category::Model => vec![Update::Model(value.to_owned())],
            Category::ThoughtLevel => vec![Update::Effort((!value.is_empty()).then(|| value.to_owned()))],
            _ => Vec::new(),
        }))
    }

    /// Keeps `model`, as [`Stopping::hold_mode`] keeps the mode.
    pub(super) fn hold_model(&mut self, model: &str) -> Option<Result<Vec<Update>, AgentError>> {
        if let Some(option) = self.held_settings().and_then(Capabilities::model) {
            let option = option.id.clone();
            return self.hold_option(&option, model);
        }
        if !self.rests() {
            return None;
        }
        self.model = Some(model.to_owned());
        Some(Ok(vec![Update::Model(model.to_owned())]))
    }

    /// Keeps the reasoning effort `effort`, as [`Stopping::hold_mode`] keeps the mode.
    pub(super) fn hold_effort(&mut self, effort: &str) -> Option<Result<Vec<Update>, AgentError>> {
        self.rests().then(|| {
            self.effort = Some(effort.to_owned());
            Ok(vec![Update::Effort(Some(effort.to_owned()))])
        })
    }
}

impl Driver {
    /// Stops the turn that runs; background work goes on (E23). A prompt still waiting for its checkpoint, or one the
    /// session was still busy for, does not go out. For the user, it also stops a turn the agent began by itself, as
    /// an agent tab does. An agent that still works on the turn ten seconds after the first stop does not react: a
    /// notice in the thread says so, and only a stop after it ends the agent, which the next prompt starts again.
    pub fn stop_turn(&mut self) {
        if self.halt.rests() {
            return;
        }
        if self.halt.shows_notice() && self.unheeded() {
            return self.end_agent();
        }
        if self.ask_to_stop() {
            self.expect_stop();
        }
    }

    /// Asks the agent to stop the turn that runs, as [`Driver::stop_turn`] does first, for a caller that is not the
    /// user: however often it asks, it never ends the agent. Whether the agent was asked.
    pub fn ask_to_stop(&mut self) -> bool {
        if self.halt.rests() {
            return false;
        }
        let user = self.for_user();
        let Some(open) = self.open.as_mut() else {
            if user {
                self.backend.cancel();
            }
            return user;
        };
        match open.phase {
            Phase::Checkpointing(_) | Phase::Retrying(_) => {
                let mut signals = Vec::new();
                self.end_turn(Outcome::Cancelled, &mut signals);
                self.later(signals);
                let works = user && self.backend.works();
                if works {
                    self.backend.cancel();
                }
                works
            }
            Phase::Running => {
                open.cancel = true;
                self.backend.cancel();
                true
            }
        }
    }

    /// Whether the turn the first stop concerned still runs.
    pub(super) fn unheeded(&self) -> bool {
        let turn = self.turn();
        !self.is_ended()
            && self.halt.asked.as_ref().is_some_and(|asked| asked.turn == turn)
            && (turn.is_some() || self.backend.works())
    }

    /// Notes the first stop of the turn that runs and looks again once the agent had its time.
    fn expect_stop(&mut self) {
        let started = !self.backend.is_replay() && (self.halt.again.is_some() || is_own(self.kind));
        if !started || self.unheeded() {
            return;
        }
        self.halt.forget(&self.backend);
        self.halt.asked = Some(Asked {
            at: self.halt.clock.now(),
            turn: self.turn(),
            notice: None,
        });
        if self.unheeded() {
            flush_after(&self.inbox, PATIENCE);
        } else {
            self.halt.asked = None;
        }
    }

    /// Tells that the agent does not react once it had its time, and forgets a stop it followed.
    pub(super) fn check_stop(&mut self) {
        if self.halt.asked.is_none() {
            return;
        }
        if !self.unheeded() {
            return self.halt.forget(&self.backend);
        }
        let now = self.halt.clock.now();
        let due = (self.halt.asked.as_ref())
            .is_some_and(|asked| asked.notice.is_none() && now.saturating_duration_since(asked.at) >= PATIENCE);
        if !due {
            return;
        }
        self.halt.told += 1;
        let key = format!("stop-{:x}-{}", self.generation, self.halt.told);
        self.backend.tell(vec![notice(
            &key,
            words::stop_unheeded(goes_on(self.kind, &self.thread, &self.backend)),
        )]);
        if let Some(asked) = self.halt.asked.as_mut() {
            asked.notice = Some(key);
        }
    }

    /// Ends the agent alone, whose turn ends as cancelled once its process is gone.
    fn end_agent(&mut self) {
        let Some(notice) = self.halt.asked.take().and_then(|asked| asked.notice) else {
            return;
        };
        let goes_on = goes_on(self.kind, &self.thread, &self.backend);
        #[cfg(feature = "own-agent")]
        if is_own(self.kind) {
            return self.renew_own(&notice);
        }
        self.halt.settings = self.backend.settings();
        self.halt.rest = Some(Rest::Ending {
            until: self.halt.clock.now() + GONE_AFTER,
            gone: false,
            notice,
            goes_on,
        });
        self.ready = false;
        self.stream = StreamState::Live;
        self.backend.stop(GRACE);
        flush_after(&self.inbox, GONE_AFTER);
    }

    /// The own agent runs in this process, so a session of its own takes over the conversation at once.
    #[cfg(feature = "own-agent")]
    fn renew_own(&mut self, key: &str) {
        let agent = self.inbox.renewed();
        let Some(renewed) = crate::own::renew(&self.backend, &agent) else {
            return;
        };
        let updates = self.settle_gone();
        self.backend = renewed;
        self.agent = agent;
        self.backend.tell(updates);
        self.backend.tell(vec![notice(key, words::agent_ended(true))]);
        let mut signals = Vec::new();
        self.after_agent(&mut signals);
        self.inbox.changed(vec![Change::Cleared]);
        self.later(signals);
    }

    /// Ends what the session held for the agent that is gone.
    fn after_agent(&mut self, signals: &mut Vec<Signal>) {
        self.thread = self.backend.snapshot();
        self.end_turn(Outcome::Cancelled, signals);
        self.requests.clear();
    }

    /// Takes in what the agent reported: of one the user ended, only that it is gone.
    pub(super) fn take_reported(&mut self, inbound: Inbound, signals: &mut Vec<Signal>) {
        match &mut self.halt.rest {
            None => self.take_in(inbound, signals),
            Some(Rest::Ending { gone, .. }) => *gone |= matches!(inbound, Inbound::Ended { .. }),
            Some(Rest::Asleep) => {}
        }
    }

    /// Lays an ended agent to rest once its process is gone, and starts it again where a prompt waits.
    pub(super) fn check_rest(&mut self, signals: &mut Vec<Signal>) {
        if let Some(Rest::Ending {
            until,
            gone,
            notice: key,
            goes_on,
        }) = &self.halt.rest
        {
            if !gone && self.halt.clock.now() < *until {
                return;
            }
            let told = notice(key, words::agent_ended(*goes_on));
            let mut updates = self.settle_gone();
            self.handing.told.keep(&updates);
            updates.extend(self.backend.snapshot().unfinished(SystemTime::now()));
            updates.push(told);
            self.backend.tell(updates);
            self.after_agent(signals);
            self.halt.rest = Some(Rest::Asleep);
        }
        if !self.queue.is_empty() {
            self.resume(signals);
        }
    }

    /// Starts the agent again that the user ended, for a call that needs it running; nothing happens while one runs.
    pub fn rouse(&mut self) {
        let mut signals = Vec::new();
        self.resume(&mut signals);
        self.later(signals);
    }

    /// Has `gate` asked before each further start of the agent, which is trusted no more once it says so (E22).
    pub fn gate_trust(&mut self, gate: TrustGate) {
        self.halt.trust = Some(gate);
    }

    fn resume(&mut self, signals: &mut Vec<Signal>) {
        if self.is_ended() || !matches!(self.halt.rest, Some(Rest::Asleep)) {
            return;
        }
        match self.halt.is_trusted() {
            Ok(true) => {}
            Ok(false) => {
                #[cfg(feature = "checkpoints")]
                {
                    self.checkpointer = None;
                }
            }
            Err(Explained(why)) => {
                self.halt.rest = None;
                self.ended = true;
                return signals.extend(not_resumed(why));
            }
        }
        let Some(mut launch) = self.halt.again.as_ref().and_then(Launch::again) else {
            return;
        };
        let thread = self.backend.snapshot();
        launch.take_up(&thread, self.halt.settings.as_ref());
        if let Some(model) = self.halt.model.take() {
            launch.model = Some(model);
        }
        if let Some(effort) = self.halt.effort.take() {
            launch.effort = Some(effort);
        }
        #[cfg(any(test, feature = "selftest"))]
        if let (crate::AgentPath::Scripted(script), Some(session)) =
            (&mut launch.path, self.backend.get::<crate::script::Session>())
        {
            *script = session.rest();
        }
        let agent = self.inbox.renewed();
        self.halt.rest = None;
        match crate::start::start(launch, &self.halt.supervisor, &agent) {
            Ok(backend) => {
                self.backend = backend;
                self.agent = agent;
                self.halt.resuming = true;
                self.thread = self.backend.snapshot();
                self.inbox.changed(vec![Change::Cleared]);
            }
            Err(error) => {
                self.ended = true;
                signals.extend(not_resumed(error.to_string()));
            }
        }
    }

    /// Shows a choice [`Stopping`] kept for the agent that rests; `None` where one runs and takes it itself.
    pub(super) fn kept(&mut self, kept: Option<Result<Vec<Update>, AgentError>>) -> Option<Result<(), AgentError>> {
        Some(kept?.map(|updates| {
            self.backend.tell(updates);
            self.later(vec![Signal::Capabilities]);
        }))
    }
}

impl Launch {
    /// Has the launch take up the conversation of `thread` with the model, effort and mode it ran with, as confirmed
    /// there or in an ACP agent's `settings`.
    fn take_up(&mut self, thread: &Thread, settings: Option<&Capabilities>) {
        let acp = self.path.kind() == PathKind::Acp;
        let (model, effort, mode) = crate::launch::confirmed(acp, thread, settings);
        self.model = model.or(self.model.take());
        self.effort = effort.or(self.effort.take());
        self.choices.mode = mode.or(self.choices.mode.take());
        if let Some(session) = thread.session() {
            // A branch taken at a rewind has an id of its own, and rewinding it again would cut off what came since.
            if self.resume.as_deref() != Some(session)
                && let crate::AgentPath::Claude { rewind, .. } = &mut self.path
            {
                *rewind = None;
            }
            self.resume = Some(session.to_owned());
        }
        self.session_id = None;
        self.thread = Some(thread.clone());
    }
}

/// Whether the agent of a session of `kind` takes the conversation of `thread` up again after it ended.
fn goes_on(kind: PathKind, thread: &Thread, backend: &Backend) -> bool {
    match kind {
        PathKind::Claude | PathKind::Codex | PathKind::OpenCode => thread.session().is_some(),
        PathKind::Acp => thread.session().is_some() && backend.settings().is_some_and(|caps| caps.load_session),
        _ => true,
    }
}

/// Whether the agent of a session of `kind` runs in this process.
fn is_own(kind: PathKind) -> bool {
    #[cfg(feature = "own-agent")]
    return kind == PathKind::Own;
    #[cfg(not(feature = "own-agent"))]
    {
        let _ = kind;
        false
    }
}

fn set_flag(backend: &Backend, option: &str, on: bool) -> Result<(), AgentError> {
    match backend.get::<ide_acp::Session>() {
        Some(session) => (session.set_flag(option, on)).map_err(|error| AgentError::explained(&error)),
        None => backend.set_option(option, if on { "true" } else { "false" }),
    }
}

/// Has `inbox` flush after `wait`, unless the session is gone by then.
fn flush_after(inbox: &Arc<Inbox>, wait: Duration) {
    let inbox = Arc::downgrade(inbox);
    timer::after(wait, move || {
        if let Some(inbox) = inbox.upgrade() {
            inbox.poke();
        }
    });
}

/// A notice the session shows under `key`, at a level every view shows.
pub(super) fn notice(key: &str, text: &str) -> Update {
    Update::Put {
        lane: Lane::Main,
        key: Some(key.to_owned()),
        at: SystemTime::now(),
        entry: EntryKind::Notice(Notice::Info {
            level: InfoLevel::Warning,
            text: text.to_owned(),
        }),
    }
}

/// The options `wanted` stands at that `now` offers and does not stand at, the model first since the others may
/// depend on it.
fn differing(wanted: &Capabilities, now: &Capabilities) -> Vec<(String, OptionValue)> {
    let mut found: Vec<(bool, String, OptionValue)> = (wanted.options.iter())
        .filter_map(|option| {
            let offered = now.options.iter().find(|offered| offered.id == option.id)?;
            let differs = match (&option.value, &offered.value) {
                (OptionValue::Select { current, .. }, OptionValue::Select { current: is, choices }) => {
                    current != is && choices.iter().any(|choice| choice.value == *current)
                }
                (OptionValue::Bool(on), OptionValue::Bool(is)) => on != is,
                _ => false,
            };
            differs.then(|| {
                (
                    option.category != Category::Model,
                    option.id.clone(),
                    option.value.clone(),
                )
            })
        })
        .collect();
    found.sort_by_key(|(later, ..)| *later);
    found.into_iter().map(|(_, id, value)| (id, value)).collect()
}

#[cfg(test)]
mod tests {
    use ide_thread::{ConfigOption, Mode, OptionChoice, ThreadId};

    use super::*;
    use crate::{AgentPath, UserChoices};

    fn select(id: &str, category: Category, current: &str, choices: &[&str]) -> ConfigOption {
        ConfigOption {
            id: id.into(),
            name: id.into(),
            description: None,
            category,
            value: OptionValue::Select {
                current: current.into(),
                choices: (choices.iter())
                    .map(|value| OptionChoice {
                        value: (*value).into(),
                        name: (*value).into(),
                        description: None,
                        group: None,
                    })
                    .collect(),
            },
        }
    }

    #[test]
    fn an_agent_that_starts_again_gets_the_settings_it_offers_and_does_not_stand_at_the_model_first() {
        let wanted = Capabilities {
            options: vec![
                select("effort", Category::ThoughtLevel, "high", &["low", "high"]),
                select("model", Category::Model, "big", &["small", "big"]),
                select("gone", Category::Other("x".into()), "a", &["a"]),
                select("same", Category::Other("x".into()), "a", &["a", "b"]),
            ],
            ..Capabilities::default()
        };
        let now = Capabilities {
            options: vec![
                select("effort", Category::ThoughtLevel, "low", &["low", "high"]),
                select("model", Category::Model, "small", &["small", "big"]),
                select("same", Category::Other("x".into()), "a", &["a", "b"]),
            ],
            ..Capabilities::default()
        };
        let changes: Vec<String> = differing(&wanted, &now).into_iter().map(|(id, _)| id).collect();
        assert_eq!(changes, ["model", "effort"]);
    }

    fn thread(session: Option<&str>) -> Thread {
        let mut thread = Thread::new(ThreadId::from("t"), "claude", "/work");
        thread.apply_all(session.map(|id| Update::Session(id.into())));
        thread.apply_all([Update::Model("opus".into()), Update::Mode("plan".into())]);
        thread
    }

    fn rewound() -> Launch {
        let path = AgentPath::Claude {
            program: "/bin/claude".into(),
            remote_control: None,
            rewind: Some(ide_thread::Rewind {
                fork_at: "a".into(),
                drops_turn: "b".into(),
            }),
        };
        let mut launch = Launch::new(path, "/work", Vec::new(), UserChoices::default());
        launch.resume = Some("first".into());
        launch.session_id = Some("chosen".into());
        launch
    }

    #[test]
    fn the_agent_takes_up_its_own_conversation_and_branches_off_only_once() {
        let mut launch = rewound();
        launch.take_up(&thread(Some("branch")), None);
        assert_eq!(launch.resume.as_deref(), Some("branch"));
        assert_eq!(launch.session_id, None);
        assert_eq!(launch.model.as_deref(), Some("opus"));
        assert_eq!(launch.choices.mode.as_deref(), Some("plan"));
        assert!(matches!(launch.path, AgentPath::Claude { rewind: None, .. }));
        assert!(launch.thread.is_some());

        let mut unbranched = rewound();
        unbranched.take_up(&thread(Some("first")), None);
        assert!(
            matches!(unbranched.path, AgentPath::Claude { rewind: Some(_), .. }),
            "the branch was never taken"
        );
    }

    #[test]
    fn an_acp_agents_settings_go_before_what_the_thread_says() {
        let launch = ide_acp::Launch::new("gemini", "Gemini", "/bin/gemini", Vec::new(), Vec::new(), "/work");
        let mut launch = Launch::new(
            AgentPath::Acp(Box::new(launch)),
            "/work",
            Vec::new(),
            UserChoices::default(),
        );
        let caps = Capabilities {
            modes: vec![Mode {
                id: "ask".into(),
                name: "Ask".into(),
                description: None,
            }],
            mode: Some("ask".into()),
            options: vec![select("model", Category::Model, "big", &["small", "big"])],
            ..Capabilities::default()
        };
        launch.take_up(&thread(Some("s")), Some(&caps));
        assert_eq!(launch.model.as_deref(), Some("big"));
        assert_eq!(launch.choices.mode.as_deref(), Some("ask"));
    }
}
