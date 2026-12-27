//! Stopping the turn that runs, also of an agent that does not react: the session says so after a while, and a
//! further stop then ends the agent alone. The session goes on with its thread and the prompts that wait, and the next
//! prompt starts the agent again with the conversation it had.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ide_agent_core::{Acceptance, AgentError, FailureKind};
use ide_core::explain::Explained;
use ide_core::timer::{self, Clock};
use ide_thread::{Change, EntryKind, InfoLevel, Lane, Notice, Thread, Update};

use super::agent::Agent;
use super::handover::Handed;
use super::held::Kept;
use super::restart::{GONE_AFTER, TrustGate};
use super::running::Stop;
use super::{Driver, Prompt, StreamState};
use crate::backend::{Backend, GRACE};
use crate::feed::Signal;
use crate::id::TurnId;
use crate::inbox::{Inbound, Inbox};
use crate::path::{GoesOn, PathKind};
use crate::turn::Outcome;
use crate::words;

/// How long an agent gets to stop its turn before the session tells that it does not react.
const PATIENCE: Duration = Duration::from_secs(10);

/// The first stop the agent has not followed yet.
struct Asked {
    at: Instant,
    /// The turn it concerns; `None` for one the agent began by itself.
    turn: Option<TurnId>,
    /// The key of the notice that tells the agent does not react, once it is shown.
    notice: Option<String>,
}

/// The patience with an agent that was asked to stop: whether it had its time, and what the thread shows of it.
pub(super) struct Patience {
    clock: Arc<dyn Clock>,
    asked: Option<Asked>,
    /// How many notices were told, which names each.
    told: u64,
}

impl Patience {
    pub(super) fn new(clock: Arc<dyn Clock>) -> Patience {
        Patience {
            clock,
            asked: None,
            told: 0,
        }
    }

    /// Whether the notice that the agent does not react is shown.
    pub(super) fn shows_notice(&self) -> bool {
        self.asked.as_ref().is_some_and(|asked| asked.notice.is_some())
    }

    fn concerns(&self, turn: Option<TurnId>) -> bool {
        self.asked.as_ref().is_some_and(|asked| asked.turn == turn)
    }

    /// Notes the first stop, of `turn`, from now on.
    fn begin(&mut self, turn: Option<TurnId>) {
        self.asked = Some(Asked {
            at: self.clock.now(),
            turn,
            notice: None,
        });
    }

    /// Forgets the first stop; what takes back its notice.
    fn forget(&mut self) -> Option<Update> {
        let key = self.take_notice()?;
        Some(Update::Remove { key })
    }

    /// Forgets the first stop and leaves its notice, whose key it is.
    fn take_notice(&mut self) -> Option<String> {
        self.asked.take()?.notice
    }

    /// Notes that the notice is shown where the agent had its time and nothing told so yet; its key, which no other
    /// driver of the thread has as each has a `generation` of its own.
    fn run_out(&mut self, generation: u64) -> Option<String> {
        let now = self.clock.now();
        let asked = (self.asked.as_mut())
            .filter(|asked| asked.notice.is_none() && now.saturating_duration_since(asked.at) >= PATIENCE)?;
        self.told += 1;
        let key = format!("stop-{generation:x}-{}", self.told);
        asked.notice = Some(key.clone());
        Some(key)
    }

    /// The key of a notice about `what`, which no other of this driver or another `generation` has.
    fn next_key(&mut self, what: &str, generation: u64) -> String {
        self.told += 1;
        format!("{what}-{generation:x}-{}", self.told)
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

/// Ends the agent of `driver` alone, which rests until a prompt starts the next; `told` shows once it is gone.
fn lay_down(driver: &mut Driver, told: Update) {
    driver.restart.lay_down(told, driver.agent.settings());
    driver.life.agent_ended();
    driver.stream = StreamState::Live;
    driver.agent.stop(GRACE);
    flush_after(&driver.inbox, GONE_AFTER);
}

impl Driver {
    /// Stops the turn that runs; background work goes on. A prompt still waiting for its checkpoint, or one the session
    /// was still busy for, does not go out. For the user, it also stops a turn the agent began by itself, as an agent
    /// tab does. An agent that still works on the turn ten seconds after the first stop does not react: a notice in the
    /// thread says so, and only a stop after it ends the agent, which the next prompt starts again.
    pub fn stop_turn(&mut self) {
        if self.restart.rests() {
            return;
        }
        if self.patience.shows_notice() && self.unheeded() {
            return self.end_agent();
        }
        if self.ask_to_stop() {
            self.expect_stop();
        }
    }

    /// Asks the agent to stop the turn that runs, as [`Driver::stop_turn`] does first, for a caller that is not the
    /// user: however often it asks, it never ends the agent. Whether the agent was asked.
    pub fn ask_to_stop(&mut self) -> bool {
        if self.restart.rests() {
            return false;
        }
        let user = self.for_user();
        match self.running.stop() {
            Stop::Idle => {
                if user {
                    self.agent.cancel();
                }
                user
            }
            Stop::Unsent => {
                let mut signals = Vec::new();
                self.end_turn(Outcome::Cancelled, &mut signals);
                self.publisher.later(signals);
                let works = user && self.agent.works();
                if works {
                    self.agent.cancel();
                }
                works
            }
            Stop::Sent => {
                self.agent.cancel();
                true
            }
        }
    }

    /// Whether the turn the first stop concerned still runs.
    pub(super) fn unheeded(&self) -> bool {
        let turn = self.turn();
        !self.is_ended() && self.patience.concerns(turn) && (turn.is_some() || self.agent.works())
    }

    /// Notes the first stop of the turn that runs and looks again once the agent had its time.
    fn expect_stop(&mut self) {
        let started = !self.agent.is_replay() && (self.restart.is_possible() || self.kind.traits().in_process);
        if !started || self.unheeded() {
            return;
        }
        self.forget_stop();
        self.patience.begin(self.turn());
        if self.unheeded() {
            flush_after(&self.inbox, PATIENCE);
        } else {
            self.patience.forget();
        }
    }

    /// Tells that the agent does not react once it had its time, and forgets a stop it followed.
    pub(super) fn check_stop(&mut self) {
        if !self.unheeded() {
            return self.forget_stop();
        }
        if let Some(key) = self.patience.run_out(self.publisher.generation()) {
            let words = words::stop_unheeded(goes_on(self.kind, self.thread(), &self.agent));
            self.agent.tell(vec![notice(&key, words)]);
        }
    }

    /// Forgets the first stop and takes back its notice.
    fn forget_stop(&mut self) {
        if let Some(update) = self.patience.forget() {
            self.agent.tell(vec![update]);
        }
    }

    /// Ends the agent alone, whose turn ends as cancelled once its process is gone.
    fn end_agent(&mut self) {
        let Some(notice) = self.patience.take_notice() else {
            return;
        };
        let goes_on = goes_on(self.kind, self.thread(), &self.agent);
        #[cfg(feature = "own-agent")]
        if self.kind.traits().in_process {
            return self.renew_own(&notice);
        }
        lay_down(self, self::notice(&notice, words::agent_ended(goes_on)));
    }

    /// Ends the agent alone after its turn and starts it again in `env`, as with another account: it takes the
    /// conversation up and gets `prompt`, once `told` shows in the thread. The prompt's turn; none where this session
    /// cannot go on so, which then stays as it is.
    pub fn go_on_in(&mut self, env: Vec<(String, String)>, told: &str, prompt: Prompt) -> Option<TurnId> {
        let able = self.restart.is_possible() && goes_on(self.kind, self.thread(), &self.agent);
        if !able || self.is_ended() || self.restart.holds() || self.turn().is_some() {
            return None;
        }
        let key = self.patience.next_key("switch", self.publisher.generation());
        self.env.clone_from(&env);
        self.restart.move_to(env);
        lay_down(self, notice(&key, told));
        self.send(prompt).ok()
    }

    /// The own agent runs in this process, so a session of its own takes over the conversation at once.
    #[cfg(feature = "own-agent")]
    fn renew_own(&mut self, key: &str) {
        let reports = self.inbox.renewed();
        let Some(renewed) = crate::own_agent::renew(&self.agent, &reports) else {
            return;
        };
        let updates = self.settle_gone();
        self.agent = Agent::new(renewed, reports);
        self.agent.tell(updates);
        self.agent.tell(vec![notice(key, words::agent_ended(true))]);
        let mut signals = Vec::new();
        self.after_agent(&mut signals);
        self.inbox.changed(vec![Change::Cleared]);
        self.publisher.later(signals);
    }

    /// Ends what the session held for the agent that is gone.
    fn after_agent(&mut self, signals: &mut Vec<Signal>) {
        self.agent.look();
        self.end_turn(Outcome::Cancelled, signals);
        self.requests.clear();
    }

    /// Takes in what the agent reported: of one the user ended, only that it is gone.
    pub(super) fn take_reported(&mut self, inbound: Inbound, signals: &mut Vec<Signal>) {
        if self.restart.hears(&inbound) {
            self.take_in(inbound, signals);
        }
    }

    /// Lays an ended agent to rest once its process is gone, and starts it again where a prompt waits.
    pub(super) fn check_rest(&mut self, signals: &mut Vec<Signal>) {
        if let Some(told) = self.restart.fall_asleep() {
            let mut updates = self.settle_gone();
            self.told.keep(&updates);
            updates.extend(self.agent.snapshot().unfinished(SystemTime::now()));
            updates.push(told);
            self.agent.tell(updates);
            self.after_agent(signals);
        }
        if !self.outgoing.is_empty() {
            self.resume(signals);
        }
    }

    /// Starts the agent again that the user ended, for a call that needs it running; nothing happens while one runs.
    pub fn rouse(&mut self) {
        let mut signals = Vec::new();
        self.resume(&mut signals);
        self.publisher.later(signals);
    }

    /// Has `gate` asked before each further start of the agent, which is trusted no more once it says so.
    pub fn gate_trust(&mut self, gate: TrustGate) {
        self.restart.set_trust_gate(gate);
    }

    fn resume(&mut self, signals: &mut Vec<Signal>) {
        if self.is_ended() || !self.restart.sleeps() {
            return;
        }
        match self.restart.is_trusted() {
            Ok(true) => {}
            Ok(false) => {
                #[cfg(feature = "checkpoints")]
                self.checkpoints.give_up();
            }
            Err(Explained(why)) => {
                self.restart.give_up();
                self.life.end();
                return signals.extend(not_resumed(why));
            }
        }
        let remote = (self.agent.get::<ide_claude::Session>()).and_then(ide_claude::Session::remote_control_chosen);
        let launch = self.restart.launch(&self.agent.snapshot(), remote);
        #[cfg(any(test, feature = "selftest"))]
        let launch = launch.map(|launch| rest_of_script(launch, &self.agent));
        let Some(launch) = launch else {
            return;
        };
        let reports = self.inbox.renewed();
        match self.restart.start(launch, &reports) {
            Ok(backend) => {
                self.agent = Agent::new(backend, reports);
                self.inbox.changed(vec![Change::Cleared]);
            }
            Err(error) => {
                self.life.end();
                signals.extend(not_resumed(error.to_string()));
            }
        }
    }

    /// Shows a choice [`Restart`](super::restart::Restart) kept for the agent that rests; `None` where one runs and takes it itself.
    pub(super) fn kept(&mut self, kept: Option<Kept>) -> Option<Result<(), AgentError>> {
        Some(kept?.map(|updates| {
            self.agent.tell(updates);
            self.publisher.later(vec![Signal::Capabilities]);
        }))
    }

    /// Settles what the agent the user ended was handed, once its process is gone: the prompt of the turn the user
    /// ended goes no more; of the others, what the agent provably did not take goes before the prompts that wait, and
    /// what nobody can tell is told as unclear. The updates for the thread.
    fn settle_gone(&mut self) -> Vec<Update> {
        self.outgoing.settle(&self.agent);
        let ended = self.turn();
        let judged: Vec<(TurnId, Acceptance)> = (self.outgoing.undecided(ended))
            .map(|handed| (handed.turn, self.judged(handed)))
            .collect();
        self.outgoing.settle_gone(ended, &judged, &self.agent)
    }

    /// What can be told of a prompt once its agent is gone, which showed nothing of it: Claude Code's own record names
    /// the prompts it took.
    fn judged(&self, handed: &Handed) -> Acceptance {
        if handed.stands == Acceptance::Absent {
            return Acceptance::Absent;
        }
        let recorded = self.kind.traits().records_prompts;
        let Some((key, session)) = handed.key.as_ref().zip(self.session_id()).filter(|_| recorded) else {
            return Acceptance::Unclear;
        };
        let config = ide_claude::history::config_dir(self.env());
        match crate::recorded::find(&config, self.folder(), session, key, handed.at) {
            Some(true) => Acceptance::Taken,
            Some(false) => Acceptance::Absent,
            None => Acceptance::Unclear,
        }
    }
}

/// `launch` with what the script of `agent` has not played yet.
#[cfg(any(test, feature = "selftest"))]
fn rest_of_script(mut launch: crate::Launch, agent: &Backend) -> crate::Launch {
    if let (crate::AgentPath::Scripted(script), Some(session)) =
        (&mut launch.path, agent.get::<crate::script::Session>())
    {
        *script = session.rest();
    }
    launch
}

/// Whether the agent of a session of `kind` takes the conversation of `thread` up again after it ended.
fn goes_on(kind: PathKind, thread: &Thread, backend: &Backend) -> bool {
    match kind.traits().goes_on {
        GoesOn::Always => true,
        GoesOn::ById => thread.session().is_some(),
        GoesOn::WhereOffered => thread.session().is_some() && backend.settings().is_some_and(|caps| caps.load_session),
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

#[cfg(test)]
mod tests {
    use ide_core::testing::ManualClock;

    use super::*;

    #[test]
    fn an_agent_gets_its_time_and_the_notice_is_told_once() {
        let clock = ManualClock::new();
        let mut patience = Patience::new(Arc::new(clock.clone()));
        let turn = Some(TurnId(1));
        assert!(patience.run_out(1).is_none(), "nobody asked it to stop");
        patience.begin(turn);
        assert!(patience.concerns(turn) && !patience.concerns(None));
        assert!(patience.run_out(1).is_none() && !patience.shows_notice());
        clock.advance(PATIENCE);
        let first = patience.run_out(1).unwrap();
        assert!(patience.shows_notice() && patience.run_out(1).is_none());
        assert_eq!(patience.forget(), Some(Update::Remove { key: first.clone() }));
        assert!(!patience.concerns(turn) && patience.forget().is_none());
        patience.begin(turn);
        clock.advance(PATIENCE);
        assert_ne!(patience.run_out(1), Some(first), "each notice has a key of its own");
    }
}
