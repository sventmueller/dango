//! Starting the agent again that the user ended alone: when its process counts as gone, whether its folder is still
//! trusted, and what the next one takes up.

use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_core::explain::Explained;
use ide_core::timer::Clock;
use ide_process::Supervisor;
use ide_thread::{Capabilities, Thread, Update};

use super::held::{Held, Kept};
use crate::backend::{Backend, GRACE};
use crate::inbox::{Inbound, Inbox};
use crate::launch::{AgentPath, Launch, LaunchError};

/// How long the session waits for an ended agent's process: longer than the supervisor takes for all its signals.
pub(super) const GONE_AFTER: Duration = Duration::from_secs(4 * GRACE.as_secs());

/// Asked right before the agent starts again: whether its folder is trusted now, or the words for why nobody can tell.
pub type TrustGate = Box<dyn FnMut() -> Result<bool, Explained> + Send>;

/// Where an agent the user ended stands.
enum Rest {
    /// Its process is being stopped.
    Ending {
        until: Instant,
        gone: bool,
        /// What tells of it in the thread once it is gone.
        told: Box<Update>,
    },
    /// It is gone; the next prompt starts it again.
    Asleep,
}

pub(super) struct Restart {
    /// The launch that starts the agent again; `None` where no process runs it.
    again: Option<Launch>,
    trust: Option<TrustGate>,
    supervisor: Supervisor,
    clock: Arc<dyn Clock>,
    rest: Option<Rest>,
    /// Whether the agent started again and has not opened the session yet.
    resuming: bool,
    held: Held,
}

impl Restart {
    pub(super) fn new(again: Option<Launch>, supervisor: Supervisor, clock: Arc<dyn Clock>) -> Restart {
        Restart {
            again,
            trust: None,
            supervisor,
            clock,
            rest: None,
            resuming: false,
            held: Held::default(),
        }
    }

    /// Whether a process runs the agent, which can be ended and started again.
    pub(super) fn is_possible(&self) -> bool {
        self.again.is_some()
    }

    pub(super) fn set_trust_gate(&mut self, gate: TrustGate) {
        self.trust = Some(gate);
    }

    /// Whether the user ended the agent and no other runs yet.
    pub(super) fn rests(&self) -> bool {
        self.rest.is_some()
    }

    /// Whether the ended agent is gone, so that another may start.
    pub(super) fn sleeps(&self) -> bool {
        matches!(self.rest, Some(Rest::Asleep))
    }

    /// Whether no agent takes calls at the moment, but one will.
    pub(super) fn holds(&self) -> bool {
        self.rests() || self.resuming
    }

    /// Has the next agent start in `env`.
    pub(super) fn move_to(&mut self, env: Vec<(String, String)>) {
        if let Some(again) = &mut self.again {
            again.env = env;
        }
    }

    /// The agent, whose choices were `settings`, is ended alone, which `told` tells once it is gone.
    pub(super) fn lay_down(&mut self, told: Update, settings: Option<Capabilities>) {
        self.held.keep(settings);
        self.rest = Some(Rest::Ending {
            until: self.clock.now() + GONE_AFTER,
            gone: false,
            told: Box::new(told),
        });
    }

    /// Whether what the agent reports counts: of one the user ended, only that it is gone.
    pub(super) fn hears(&mut self, inbound: &Inbound) -> bool {
        match &mut self.rest {
            None => true,
            Some(Rest::Ending { gone, .. }) => {
                *gone |= matches!(inbound, Inbound::Ended { .. });
                false
            }
            Some(Rest::Asleep) => false,
        }
    }

    /// The ended agent counts as gone from now on where its process is or had its time; the notice that tells so, once.
    pub(super) fn fall_asleep(&mut self) -> Option<Update> {
        let Some(Rest::Ending { until, gone, told }) = &self.rest else {
            return None;
        };
        if !gone && self.clock.now() < *until {
            return None;
        }
        let told = Update::clone(told);
        self.rest = Some(Rest::Asleep);
        Some(told)
    }

    /// Gives up starting the agent again, as the session ends; whether its process is gone already, whose end no event
    /// tells any more.
    pub(super) fn give_up(&mut self) -> bool {
        matches!(self.rest.take(), Some(Rest::Asleep | Rest::Ending { gone: true, .. }))
    }

    /// Takes in the folder's trust as it is now, which only ever lowers the one the session started with.
    pub(super) fn is_trusted(&mut self) -> Result<bool, Explained> {
        let trusted = self.trust.as_mut().map_or(Ok(true), |gate| gate())?;
        if let Some(again) = self.again.as_mut().filter(|_| !trusted) {
            again.trusted = false;
        }
        Ok(trusted)
    }

    /// The launch of the next agent, which takes up the conversation of `thread` with what the user chose since, also
    /// for Claude's Remote Control in `remote`.
    pub(super) fn launch(&mut self, thread: &Thread, remote: Option<bool>) -> Option<Launch> {
        if let Some(AgentPath::Claude { remote_control, .. }) = self.again.as_mut().map(|again| &mut again.path) {
            *remote_control = remote.or(*remote_control);
        }
        let mut launch = self.again.as_ref().and_then(Launch::again)?;
        launch.take_up(thread, self.held.settings());
        self.held.go_with(&mut launch);
        Some(launch)
    }

    /// Starts `launch`, whose session reports to `reports`; the rest is over, also where that fails.
    pub(super) fn start(&mut self, launch: Launch, reports: &Arc<Inbox>) -> Result<Backend, LaunchError> {
        self.rest = None;
        let backend = crate::start::start(launch, &self.supervisor, reports)?;
        self.resuming = true;
        Ok(backend)
    }

    /// The agent opened the conversation: hands `backend` what its start did not take.
    pub(super) fn opened(&mut self, backend: &Backend) {
        self.resuming = false;
        self.held.hand_over(backend);
    }

    /// The settings while no agent takes calls, as the user last chose them.
    pub(super) fn held_settings(&self) -> Option<&Capabilities> {
        self.held.settings().filter(|_| self.holds())
    }

    fn holding(&mut self) -> Option<&mut Held> {
        self.holds().then_some(&mut self.held)
    }

    /// Keeps the mode `mode` for the next agent; `None` where one runs and takes it itself.
    pub(super) fn hold_mode(&mut self, mode: &str) -> Option<Kept> {
        self.holding()?.mode(mode)
    }

    /// Keeps the setting `option` at `value`, as [`Restart::hold_mode`] keeps the mode.
    pub(super) fn hold_option(&mut self, option: &str, value: &str) -> Option<Kept> {
        self.holding()?.option(option, value)
    }

    /// Keeps `model`, as [`Restart::hold_mode`] keeps the mode.
    pub(super) fn hold_model(&mut self, model: &str) -> Option<Kept> {
        if let Some(kept) = self.holding()?.model_option(model) {
            return Some(kept);
        }
        self.rests().then(|| self.held.model(model))
    }

    /// Keeps the reasoning effort `effort`, as [`Restart::hold_mode`] keeps the mode.
    pub(super) fn hold_effort(&mut self, effort: &str) -> Option<Kept> {
        self.rests().then(|| self.held.effort(effort))
    }
}

impl Launch {
    /// Has the launch take up the conversation of `thread` with the model, effort and mode it ran with, as confirmed
    /// there or in an ACP agent's `settings`.
    fn take_up(&mut self, thread: &Thread, settings: Option<&Capabilities>) {
        let (model, effort, mode) = crate::launch::confirmed(self.path.kind(), thread, settings);
        self.model = model.or(self.model.take());
        self.effort = effort.or(self.effort.take());
        self.choices.mode = mode.or(self.choices.mode.take());
        if let Some(session) = thread.session() {
            // A branch taken at a rewind has an id of its own, and rewinding it again would cut off what came since.
            if self.resume.as_deref() != Some(session)
                && let AgentPath::Claude { rewind, .. } = &mut self.path
            {
                *rewind = None;
            }
            self.resume = Some(session.to_owned());
        }
        self.session_id = None;
        self.thread = Some(thread.clone());
    }
}

#[cfg(test)]
mod tests {
    use ide_core::testing::ManualClock;
    use ide_thread::{Category, Mode, ThreadId};

    use super::super::held::tests::select;
    use super::super::stopping::notice;
    use super::*;
    use crate::UserChoices;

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

    fn restart() -> (Restart, ManualClock) {
        let clock = ManualClock::new();
        (
            Restart::new(Some(rewound()), Supervisor::new(), Arc::new(clock.clone())),
            clock,
        )
    }

    #[test]
    fn an_ended_agent_counts_as_gone_once_it_says_so_or_had_its_time() {
        let (mut restart, clock) = restart();
        restart.lay_down(notice("n", "ended"), None);
        assert!(restart.rests() && !restart.sleeps());
        assert!(!restart.hears(&Inbound::Capabilities), "it no longer counts");
        assert!(restart.fall_asleep().is_none());
        assert!(!restart.hears(&Inbound::Ended { stderr: String::new() }));
        assert!(restart.fall_asleep().is_some() && restart.sleeps());
        assert!(restart.fall_asleep().is_none(), "it is told once");

        restart.lay_down(notice("n", "ended"), None);
        clock.advance(GONE_AFTER);
        assert!(restart.fall_asleep().is_some());
        assert!(restart.give_up() && !restart.rests());
        assert!(restart.hears(&Inbound::Capabilities));
    }

    #[test]
    fn choices_are_kept_only_while_no_agent_takes_them() {
        let (mut restart, _) = restart();
        assert!(restart.hold_model("big").is_none() && restart.hold_effort("high").is_none());
        restart.lay_down(notice("n", "ended"), None);
        assert!(restart.hold_model("big").is_some() && restart.hold_effort("high").is_some());
        let launch = restart.launch(&thread(Some("s")), None).unwrap();
        assert_eq!(
            (launch.model.as_deref(), launch.effort.as_deref()),
            (Some("big"), Some("high"))
        );
    }

    #[test]
    fn remote_control_stays_as_the_user_chose_it_over_every_further_start() {
        let (mut restart, _) = restart();
        let mut chosen = |remote| match restart.launch(&thread(None), remote).unwrap().path {
            AgentPath::Claude { remote_control, .. } => remote_control,
            _ => panic!("another path"),
        };
        assert_eq!(chosen(None), None, "as the settings ask");
        assert_eq!(chosen(Some(false)), Some(false));
        assert_eq!(chosen(None), Some(false), "the second agent was not asked to change it");
        assert_eq!(chosen(Some(true)), Some(true));
    }

    #[test]
    fn lost_trust_never_comes_back_to_the_launch() {
        let (mut restart, _) = restart();
        restart.again.as_mut().unwrap().trusted = true;
        restart.set_trust_gate(Box::new(|| Ok(false)));
        assert!(!restart.is_trusted().unwrap());
        restart.set_trust_gate(Box::new(|| Ok(true)));
        assert!(restart.is_trusted().unwrap());
        assert!(!restart.launch(&thread(None), None).unwrap().trusted);
    }
}
