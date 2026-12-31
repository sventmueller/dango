//! Agents that lead agents (E581): one starts others in tabs of their own, follows and stops them, and hands its task
//! over. Who opened a tab stands in the tab, so it survives a restart: a started agent starts no others, and an agent
//! leads only those it started.

use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use ide_agent_core::language::Cancellation;
use ide_agent_host::notify::Notice;
use ide_companion::{Action, Kind, Status};
use ide_core::LockRepairing;
use ide_mcp::link::Reason;
use ide_mcp::policy::{Caller, RUNNING_AT_ONCE};
use ide_server_cloud::{catalogue, settings, view};
use ide_session::{Command, Freedom, PortableLaunch, PortablePath, Prompt, Reply, handover};
use ide_thread::Attachment;
use ide_thread::actor::{self, Actor};
use ide_wire::{Content, Opening};
use splat_i18n::{t, tf};

use super::calls::{Call, Found, Project, Who, running, thread};
use super::for_central::LEADER;
use super::{asking, connectors, effects, order_services, servers, words};
use crate::hub::Hub;
use crate::sessions::{self, Agent, Asked};
use crate::tabs::place::Place;
use crate::tabs::{Tab, Workspace};
use crate::{launching, tab_calls};

/// How often a waiting call looks at its threads.
const LOOK: Duration = Duration::from_secs(1);
/// How often the agent that hands over is looked at until it rests, and after how many calm looks it does.
const CHECK: Duration = Duration::from_millis(250);
const CALM: u32 = 3;
/// How long it has to rest until its session is ended.
const GIVE_UP: Duration = Duration::from_secs(25);

/// How long an agent may take to open its conversation, a little longer than its handshake and the opening may.
const OPENS: Duration = Duration::from_secs(130);

const NOT_LED: &str = "You can only lead threads you started yourself.";

/// Where a thread stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum State {
    Running,
    Waits,
    Failed,
    Done,
    Closed,
}

impl State {
    pub(super) fn words(self) -> &'static str {
        match self {
            State::Running => "running",
            State::Waits => "waits for the user",
            State::Failed => "failed",
            State::Done => "done",
            State::Closed => "closed",
        }
    }

    fn of(status: Status, works: bool) -> State {
        match status {
            Status::Waiting => State::Waits,
            Status::Running => State::Running,
            _ if works => State::Running,
            Status::Failed => State::Failed,
            _ => State::Done,
        }
    }
}

/// Whether other agents can start one of `agent`: the own agent runs in the app, which holds its key.
pub(super) fn can_start(agent: &str) -> bool {
    catalogue::agent(agent).is_some()
}

pub(super) fn session_state(hub: &Hub, session: u64) -> Option<State> {
    let agent = sessions::agent(hub.agents(), session)?;
    // A prompt that was just sent has not reached the thread yet.
    let works = sessions::works(hub.agents(), session).unwrap_or(true);
    Some(State::of(view::status(&agent.thread), works))
}

pub(super) fn state(hub: &Hub, found: &Found) -> State {
    let shown = || (found.tab.client.as_ref()).map(|client| State::of(client.status, false));
    (found.session)
        .and_then(|session| session_state(hub, session))
        .or_else(shown)
        .unwrap_or(State::Closed)
}

/// Whether `who` started the thread of `tab`; one that did so before its own tab was known here did it by its key.
fn leads(who: &Who, tab: &Tab) -> bool {
    let leader = (tab.opened_by.as_ref()).and_then(Actor::leader);
    leader.is_some_and(|leader| leader == who.leader || leader == who.key)
}

pub(super) fn run(hub: &Arc<Hub>, call: &Call, who: &Who, project: &Project) -> Result<String, Reason> {
    if who.led {
        return Err("Another agent started you, so you cannot lead agents yourself.".into());
    }
    match call.tool.name {
        "start_thread" => start(hub, call, who, project),
        "hand_over" => hand_over(hub, call, who),
        "work_on_server" => servers::work(hub, call, who),
        "new_order" if order_services::asks(call) => order_services::make(hub, call, (who, project)),
        "new_order" => {
            let order = Action::NewOrder {
                workspace: project.id.clone(),
                text: call.text("text").to_owned(),
            };
            effects::act(hub, &order, who)?;
            Ok("The work order waits in the Software Factory; `workspaces` lists it.".to_owned())
        }
        "send_prompt" => {
            let session = led(hub, call, who)?;
            let _alone = alone(hub);
            if (hub.tool_server().on_hold.lock_repairing(HOLDING, |_| {})).contains(&session) {
                return Err("The user has to allow this thread to work first.".into());
            }
            may_begin(hub, session, who)?;
            // One that works already takes no further place.
            if !matches!(session_state(hub, session), Some(State::Running | State::Waits)) {
                has_place(hub)?;
            }
            call.go_on()?;
            connectors::pass(hub, &who.key, call.text("thread"));
            send(hub, session, call.text("text"), who)?;
            Ok("Sent.".to_owned())
        }
        "stop_thread" => {
            let session = led(hub, call, who)?;
            call.go_on()?;
            let by = Actor::agent(&who.name, None);
            match sessions::ask_command(hub.agents(), session, Command::StopTurn, &by) {
                Asked::Reply(_) => Ok("Stopped.".to_owned()),
                Asked::Gone => Err("The thread has ended.".into()),
                Asked::NotRun(why) => Err(why.reason.into()),
                Asked::Unknown => Err("The server did not answer in time; look at the thread's state.".into()),
            }
        }
        "close_thread" => {
            let found = thread(hub, call.text("thread"), &running(hub)?)?;
            if !leads(who, &found.tab) {
                return Err(NOT_LED.into());
            }
            let session = found.named(hub).ok_or("The thread is closed already.")?;
            call.go_on()?;
            effects::act(hub, &Action::Close { session }, who)?;
            Ok("Closed.".to_owned())
        }
        _ => Err("The server does not know this tool.".into()),
    }
}

/// The session of the thread `call` names, which `who` started; one that rests over a restart begins again.
fn led(hub: &Hub, call: &Call, who: &Who) -> Result<u64, Reason> {
    let found = thread(hub, call.text("thread"), &running(hub)?)?;
    if !leads(who, &found.tab) {
        return Err(NOT_LED.into());
    }
    found.session.ok_or_else(|| "The thread has ended.".into())
}

/// Refuses the first task of a thread that works with more freedom than `who` may give it: what the user was asked about
/// it is forgotten when the server restarts.
fn may_begin(hub: &Hub, session: u64, who: &Who) -> Result<(), Reason> {
    let agent = sessions::agent(hub.agents(), session).ok_or("The thread has ended.")?;
    let over_acp = matches!(
        catalogue::agent(agent.thread.agent()),
        Some(ide_session::agents::Agent::Acp(_))
    );
    if !over_acp || !agent.thread.entries(&ide_thread::Lane::Main).is_empty() {
        return Ok(());
    }
    let Some(most) = bounds(hub, who, &running(hub)?)?.most(false) else {
        return Ok(());
    };
    let key = catalogue::key(agent.thread.agent());
    if most == Freedom::Full || agent.thread.mode().is_some_and(|mode| most.covers(&key, mode)) {
        return Ok(());
    }
    Err("This thread never got a task, and nothing says that it works as carefully as you. Close it and start a new one, so that the user is asked.".into())
}

fn send(hub: &Hub, session: u64, text: &str, who: &Who) -> Result<(), Reason> {
    send_by(hub, session, (text, Vec::new()), &Actor::agent(&who.name, None)).map_err(|(why, _)| why)
}

/// Gives the thread of `session` the message `text` with `files`; the error says as well whether nobody knows if it arrived.
pub(super) fn send_by(
    hub: &Hub,
    session: u64,
    (text, files): (&str, Vec<Attachment>),
    by: &Actor,
) -> Result<(), (Reason, bool)> {
    let mut prompt = Prompt::new(text);
    prompt.message.attachments = files;
    let not = |why: Reason| Err((why, false));
    match sessions::ask_send(hub.agents(), session, prompt, (None, by)) {
        Asked::Reply(reply) => match *reply {
            Reply::Sent(Ok(_)) => Ok(()),
            Reply::Sent(Err(why)) => not(format!("The agent did not take the message: {why}").into()),
            _ => not("The agent did not take the message.".into()),
        },
        Asked::Unknown => Err((
            "The server did not answer in time, so the message may or may not have arrived; read the thread before you send it again."
                .into(),
            true,
        )),
        Asked::Gone => not("The thread has ended.".into()),
        Asked::NotRun(why) => not(why.reason.into()),
    }
}

/// Held while an agent takes one of the places for agents that agents lead.
pub(super) fn alone(hub: &Hub) -> std::sync::MutexGuard<'_, ()> {
    (hub.tool_server().starting).lock_repairing("agents that start agents", |()| {})
}

fn has_place(hub: &Hub) -> Result<(), Reason> {
    if led_working(hub) >= RUNNING_AT_ONCE {
        return Err(Reason::from(format!(
            "{RUNNING_AT_ONCE} threads started by agents already work; wait for one with `wait_for_threads`."
        )));
    }
    Ok(())
}

/// The threads agents lead that work or wait for the user; one that took a task over stands for the one before it.
fn led_working(hub: &Hub) -> usize {
    let kept = hub.tabs().kept();
    let led = (kept.workspaces.iter().flat_map(|workspace| &workspace.tabs))
        .filter(|tab| tab.kind == Kind::Agent && !tab.stopped)
        .filter(|tab| {
            let leader = tab.opened_by.as_ref().and_then(Actor::leader);
            // Those of the central workspace have places of their own.
            leader.is_some_and(|leader| leader != LEADER)
        })
        .filter_map(|tab| tab.session);
    led.filter(|session| matches!(session_state(hub, *session), Some(State::Running | State::Waits)))
        .count()
}

/// How free the agent of `who` is in the mode it runs in now; unknown for one outside. A mode nobody here knows counts
/// as one that asks.
fn freedom(hub: &Hub, who: &Who, agents: &[Agent]) -> Result<Option<Freedom>, Reason> {
    if who.caller == Caller::Outside {
        return Ok(None);
    }
    let (agent, modes) = match agents.iter().find(|agent| Some(agent.id) == who.session) {
        Some(agent) => (agent.thread.agent().to_owned(), settings::modes_now(hub, agent)),
        None => {
            let tab = thread(hub, &who.key, agents)?.tab;
            let (Some(agent), Some(client)) = (tab.agent, tab.client) else {
                return Ok(Some(Freedom::Ask));
            };
            let modes = client.modes.into_iter().filter(|mode| mode.checked);
            (agent, modes.map(|mode| mode.id).collect())
        }
    };
    let known = Freedom::of(&catalogue::key(&agent), &modes.join(" "));
    Ok(Some(known.unwrap_or(Freedom::Ask)))
}

/// What limits an agent as it starts another, which gets the same.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bounds {
    pub(super) freedom: Option<Freedom>,
    pub(super) sandboxed: bool,
}

pub(super) fn bounds(hub: &Hub, who: &Who, agents: &[Agent]) -> Result<Bounds, Reason> {
    let sandboxed = match (who.caller, who.session) {
        (Caller::Outside, _) => false,
        (Caller::Thread, Some(session)) => {
            sessions::sandboxed(hub.agents(), session).ok_or("The server does not answer now; try again later.")?
        }
        (Caller::Thread, None) => {
            let tab = thread(hub, &who.key, agents)?.tab;
            tab.client.is_some_and(|client| client.sandboxed)
        }
    };
    Ok(Bounds {
        freedom: freedom(hub, who, agents)?,
        sandboxed,
    })
}

impl Bounds {
    /// The most an agent may do unasked; only Claude can be started in the sandbox from here, another agent asks before
    /// what the sandbox would hold back.
    fn most(self, claude: bool) -> Option<Freedom> {
        if self.sandboxed && !claude {
            Some(self.freedom.map_or(Freedom::Edits, Freedom::without_sandbox))
        } else {
            self.freedom
        }
    }

    /// Lays them on `launch` of `agent`.
    fn lay_on(self, launch: &mut PortableLaunch, agent: &str) {
        let claude = matches!(launch.path, PortablePath::Claude { .. });
        launch.choices.sandbox = self.sandboxed && claude;
        let Some(freedom) = self.most(claude) else { return };
        let fixed = claude || matches!(launch.path, PortablePath::Codex { .. });
        let closest = freedom.modes_of(&catalogue::key(agent)).first().copied();
        launch.choices.mode = closest.filter(|_| fixed).map(str::to_owned);
        launch.choices.freedom = (!fixed).then_some(freedom);
    }
}

/// What a new tab of an agent begins as.
pub(super) struct New<'a> {
    pub(super) agent: &'a str,
    /// The folder of the workspace the tab stands in, and the one its agent works in.
    pub(super) workspace: &'a std::path::Path,
    pub(super) cwd: &'a std::path::Path,
    pub(super) title: Option<String>,
    /// None for one that works as the user set it.
    pub(super) bounds: Option<Bounds>,
    pub(super) by: Actor,
}

const HOLDING: &str = "the sessions on hold";

/// A session that began in a tab of its own.
pub(super) struct Begun<'a> {
    hub: &'a Hub,
    pub(super) session: u64,
    pub(super) tab: String,
    /// The most its agent may do unasked, where only its open conversation tells whether it has such a mode. Until this
    /// is dropped no agent gives it a prompt.
    unsure: Option<Freedom>,
}

impl Drop for Begun<'_> {
    fn drop(&mut self) {
        if self.unsure.is_some() {
            let mut on_hold = self.hub.tool_server().on_hold.lock_repairing(HOLDING, |_| {});
            on_hold.retain(|session| *session != self.session);
        }
    }
}

/// Why an agent does not get its task.
enum Unfit {
    /// It opened no conversation.
    Silent,
    /// It works with more freedom than its starter, and the user did not agree.
    Freer(Reason),
}

impl From<Unfit> for Reason {
    fn from(why: Unfit) -> Reason {
        match why {
            Unfit::Silent => "The agent opened no conversation, so its mode is not known; the user may have to sign in to it first. Its tab was closed.".into(),
            Unfit::Freer(why) => {
                let why = String::from(why);
                Reason::from(format!(
                    "This agent has no mode as careful as yours, so the user has to allow it each time. Its tab was closed. {why}"
                ))
            }
        }
    }
}

impl Begun<'_> {
    /// Has the user agree where the agent works with more freedom than it may; its tab closes if it stays without a task.
    fn fits(&self, asks: (&Who, &Project), agent: &str, cancel: &Cancellation) -> Result<(), Unfit> {
        let fits = self.agreed(asks, agent, cancel);
        if fits.is_err() {
            self.close(asks.0);
        }
        fits
    }

    fn agreed(&self, asks: (&Who, &Project), agent: &str, cancel: &Cancellation) -> Result<(), Unfit> {
        let Some(most) = self.unsure else { return Ok(()) };
        let mode = self.mode(cancel)?;
        if mode.is_some_and(|mode| most.covers(&catalogue::key(agent), &mode)) {
            return Ok(());
        }
        let words = words::freer(asks.0, &catalogue::name(agent));
        (asking::ask(self.hub, asks, "start_thread", words, cancel).map(drop)).map_err(Unfit::Freer)
    }

    /// The mode the agent works in once it opened its conversation, where it tells one.
    fn mode(&self, cancel: &Cancellation) -> Result<Option<String>, Unfit> {
        let until = Instant::now() + OPENS;
        while Instant::now() < until && !cancel.is_cancelled() {
            let agent = sessions::agent(self.hub.agents(), self.session).ok_or(Unfit::Silent)?;
            if agent.thread.session().is_some() {
                return Ok(agent.thread.mode().map(str::to_owned));
            }
            std::thread::sleep(CHECK);
        }
        Err(Unfit::Silent)
    }

    fn close(&self, who: &Who) {
        let by = Actor::agent(&who.name, None);
        if let ide_wire::Reply::Refused(why) = tab_calls::close(self.hub.work(), &self.tab, &by) {
            ide_core::diag::report("closing the tab of an agent that was not allowed", &why.reason);
        }
    }
}

/// Opens a tab and starts its session within the bounds, while the caller holds [`alone`].
pub(super) fn open<'a>(hub: &'a Hub, new: New<'_>) -> Result<Begun<'a>, Reason> {
    let place = Place::unlisted(new.workspace.to_path_buf(), true);
    let mut launch = launching::launch(hub.work(), new.agent, &place)
        .ok_or_else(|| format!("The agent `{}` is not installed here.", new.agent))?;
    launch.folder = new.cwd.to_path_buf();
    launch.there = Some((new.cwd.to_path_buf(), new.cwd.to_path_buf()));
    if let Some(bounds) = new.bounds {
        bounds.lay_on(&mut launch, new.agent);
    }
    let lists_settings = !matches!(launch.path, PortablePath::Claude { .. });
    let over_acp = matches!(launch.path, PortablePath::Acp(_));
    let most = new.bounds.and_then(|bounds| bounds.most(false));
    let unsure = most.filter(|most| over_acp && *most < Freedom::Full);
    let opening = Opening::Agent {
        agent: new.agent.to_owned(),
        launch: Some(Content::of(&launch).map_err(|error| error.to_string())?),
    };
    let opened = tab_calls::open_in(hub.work(), &place, opening, (new.title, None), (None, &new.by))
        .map_err(|why| why.reason().to_owned())?;
    let session = opened.session.ok_or("The agent did not start.")?;
    if unsure.is_some() {
        (hub.tool_server().on_hold.lock_repairing(HOLDING, |_| {})).push(session);
    }
    let begun = Begun {
        hub,
        session,
        tab: opened.entry.id,
        unsure,
    };
    if lists_settings {
        launching::choose_for(hub.work(), session, new.agent);
    }
    Ok(begun)
}

/// The agent `call` names, where it can run.
fn agent<'a>(hub: &Hub, call: &'a Call, project: &Project, agents: &[Agent]) -> Result<&'a str, Reason> {
    let shown = ide_server_cloud::snapshot::snapshot(hub, agents, &hub.companion().identity());
    let offered: Vec<String> = (shown.workspaces.into_iter())
        .filter(|workspace| workspace.id == project.id)
        .flat_map(|workspace| workspace.agents)
        .map(|agent| agent.id)
        .filter(|agent| can_start(agent))
        .collect();
    let named = call.text("agent");
    if offered.iter().any(|agent| agent == named) {
        Ok(named)
    } else {
        Err(Reason::from(format!(
            "There is no agent `{named}` here; there are: {}.",
            offered.join(", ")
        )))
    }
}

fn start(hub: &Hub, call: &Call, who: &Who, project: &Project) -> Result<String, Reason> {
    let agents = running(hub)?;
    let agent = agent(hub, call, project, &agents)?;
    let mut place = alone(hub);
    has_place(hub)?;
    call.go_on()?;
    let own = project.id == who.home.id;
    let bounds = bounds(hub, who, &agents)?;
    let begun = open(
        hub,
        New {
            agent,
            workspace: &project.folder,
            cwd: if own { &who.cwd } else { &project.folder },
            title: None,
            bounds: Some(bounds),
            by: Actor::agent(&who.name, Some(&who.leader)),
        },
    )?;
    let session = begun.session;
    if begun.unsure.is_some() {
        // The user may take long to answer, and others start agents meanwhile.
        drop(place);
        begun.fits((who, project), agent, &call.cancel)?;
        place = alone(hub);
        has_place(hub).inspect_err(|_| begun.close(who))?;
    }
    let thread = sessions::agent(hub.agents(), session)
        .map(|agent| agent.thread.id().to_string())
        .ok_or("The agent did not start.")?;
    connectors::pass(hub, &who.key, &thread);
    send(hub, session, call.text("prompt"), who)
        .map_err(|why| Reason::from(format!("Thread {thread} is open, but has no task yet. {why}")))?;
    drop(place);
    let mode = match bounds.freedom {
        Some(_) => "in the mode closest to yours",
        None => "in the mode the user picked last, as yours is not known",
    };
    Ok(format!(
        "Started thread {thread} {mode}. Follow it with `wait_for_threads`."
    ))
}

fn hand_over(hub: &Arc<Hub>, call: &Call, who: &Who) -> Result<String, Reason> {
    let agents = running(hub)?;
    let session = who.session.ok_or("Only the user can hand this thread over.")?;
    let found = thread(hub, &who.key, &agents)?;
    let to = agent(hub, call, &found.project, &agents)?.to_owned();
    call.go_on()?;
    let reserved = Reserved::take(hub, &who.key).ok_or("This thread is already handed over.")?;
    let handing = Handing {
        summary: call.text("summary").to_owned(),
        bounds: bounds(hub, who, &agents)?,
        who: who.clone(),
        tab: found.tab,
        project: found.project,
        session,
        to,
        reserved,
    };
    let hub = Arc::clone(hub);
    // The answer goes first: handing over stops this agent's turn.
    ide_core::thread::detach_or_run("server-hand-over", move || handing.finish(&hub));
    Ok("Handed over. Stop working on this task now.".to_owned())
}

/// Keeps a thread from being handed over twice while it is on its way.
struct Reserved {
    hub: Weak<Hub>,
    thread: String,
}

const HANDING: &str = "the threads that are handed over";

impl Reserved {
    fn take(hub: &Arc<Hub>, thread: &str) -> Option<Reserved> {
        let mut handing = hub.tool_server().handing.lock_repairing(HANDING, |_| {});
        let is_free = handover::handed_to(thread).is_none() && handing.insert(thread.to_owned());
        is_free.then(|| Reserved {
            hub: Arc::downgrade(hub),
            thread: thread.to_owned(),
        })
    }
}

impl Drop for Reserved {
    fn drop(&mut self) {
        if let Some(hub) = self.hub.upgrade() {
            (hub.tool_server().handing.lock_repairing(HANDING, |_| {})).remove(&self.thread);
        }
    }
}

/// A task on its way from one agent to another.
struct Handing {
    who: Who,
    tab: Tab,
    project: Project,
    session: u64,
    to: String,
    summary: String,
    bounds: Bounds,
    reserved: Reserved,
}

impl Handing {
    fn finish(self, hub: &Hub) {
        std::thread::sleep(LOOK);
        let left = rest(hub, self.session);
        let name = catalogue::name(&self.to);
        // Only what the next agent took counts as handed over, also where the server ends on the way.
        if let Err(why) = self.open(hub, left) {
            ide_core::diag::report("handing a thread over", &why);
            hub.agents().post_notice(&Notice {
                key: format!("hand-over {}", self.who.key),
                title: tf("Nicht an {} weitergegeben", &[&name]),
                body: why.into(),
            });
        } else {
            handover::remember(&self.reserved.thread, Some(&name));
        }
    }

    /// Starts the next agent on the task of the one before, whose thread is `left`.
    fn open(&self, hub: &Hub, left: Option<Agent>) -> Result<(), Reason> {
        let gone = || Reason::from(t("Der Thread ist nicht mehr offen."));
        let thread = left.ok_or_else(gone)?.thread;
        let from = catalogue::name(thread.agent());
        let prompt = handover::prompt(&thread, &from, Some(&self.summary));
        let leader = (self.tab.opened_by.as_ref()).and_then(Actor::leader);
        let place = alone(hub);
        let begun = open(
            hub,
            New {
                agent: &self.to,
                workspace: &self.project.folder,
                cwd: &self.who.cwd,
                title: Some(self.tab.title.clone()).filter(|title| !title.is_empty() && *title != from),
                bounds: Some(self.bounds),
                by: Actor::agent(&self.who.name, leader),
            },
        )?;
        drop(place);
        let fits = begun.fits((&self.who, &self.project), &self.to, &Cancellation::new());
        fits.map_err(|why| match why {
            Unfit::Silent => {
                t("Der Agent hat keine Unterhaltung begonnen. Vielleicht musst du dich bei ihm erst anmelden.")
            }
            Unfit::Freer(_) => {
                t("Dieser Agent hat keinen ebenso vorsichtigen Modus, und du hast ihn nicht zugelassen.")
            }
        })?;
        if let Some(next) = sessions::agent(hub.agents(), begun.session) {
            connectors::pass(hub, &self.who.key, next.thread.id().as_str());
        }
        send(hub, begun.session, &prompt, &self.who)
    }
}

/// Stops session `session` and waits until it rests, as two agents must not work in one folder at once; its thread then,
/// also where the session had to be ended, and none where it is gone.
fn rest(hub: &Hub, session: u64) -> Option<Agent> {
    let until = Instant::now() + GIVE_UP;
    let by = Actor::of(actor::SERVER);
    let stop = || drop(sessions::ask_command(hub.agents(), session, Command::StopTurn, &by));
    stop();
    let mut calm = 0;
    while calm < CALM {
        std::thread::sleep(CHECK);
        match session_state(hub, session) {
            None => return None,
            Some(State::Running | State::Waits) if Instant::now() >= until => {
                let left = sessions::agent(hub.agents(), session);
                sessions::end(hub.agents(), session, &by);
                return left;
            }
            Some(State::Running | State::Waits) => {
                // Ended work can have it begin another turn at once.
                if calm > 0 {
                    stop();
                }
                calm = 0;
            }
            Some(_) => calm += 1,
        }
    }
    sessions::agent(hub.agents(), session)
}

/// Waits until every named thread is done or one needs the user.
pub(super) fn wait(hub: &Hub, call: &Call, who: &Who) -> Result<String, Reason> {
    let named = call.arguments.get("threads").and_then(|threads| threads.as_array());
    let agents = running(hub)?;
    let mut threads = Vec::new();
    for id in named.into_iter().flatten().filter_map(|thread| thread.as_str()) {
        let found = thread(hub, id, &agents)?;
        if found.project.id != who.home.id && !leads(who, &found.tab) {
            return Err(Reason::from(format!("There is no thread {id} in your workspace.")));
        }
        threads.push((id, found));
    }
    drop(agents);
    let seconds = call.number("seconds").unwrap_or(600).min(3600);
    let until = Instant::now() + Duration::from_secs(seconds);
    loop {
        let states: Vec<(&str, State)> = (threads.iter())
            .map(|(id, found)| (*id, state_now(hub, found)))
            .collect();
        let running = states.iter().any(|(_, state)| *state == State::Running);
        let needed = states.iter().any(|(_, state)| *state == State::Waits);
        if !running || needed || Instant::now() >= until {
            let lines: Vec<String> = (states.iter())
                .map(|(thread, state)| format!("{thread}: {}", state.words()))
                .collect();
            return Ok(lines.join("\n") + "\nRead a thread's answer with `read_thread`.");
        }
        if call.cancel.is_cancelled() {
            return Err("Cancelled.".into());
        }
        std::thread::sleep(LOOK);
    }
}

/// [`state`] as the thread's tab stands now, which may have closed since it was found.
fn state_now(hub: &Hub, found: &Found) -> State {
    // A tab the server keeps learns its conversation on the way, one only a client shows has no id.
    let same = |tab: &&Tab| match found.tab.id.as_str() {
        "" => tab.backing == found.tab.backing,
        id => tab.id == id,
    };
    let of = |workspace: Workspace| workspace.tabs.iter().find(same).cloned();
    let Some(tab) = hub.tabs().kept().workspaces.into_iter().find_map(of) else {
        return State::Closed;
    };
    state(
        hub,
        &Found {
            project: found.project.clone(),
            tab,
            session: found.session,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laid(path: PortablePath, agent: &str, freedom: Option<Freedom>) -> ide_session::UserChoices {
        let launch = ide_session::Launch::new(
            ide_session::AgentPath::claude("claude"),
            "/w",
            Vec::new(),
            ide_session::UserChoices::default(),
        );
        let mut launch = launch.portable().expect("crosses");
        launch.path = path;
        let bounds = Bounds {
            freedom,
            sandboxed: true,
        };
        bounds.lay_on(&mut launch, agent);
        launch.choices
    }

    #[test]
    fn an_agent_started_from_a_sandbox_runs_in_one_or_asks() {
        let claude = || PortablePath::Claude {
            program: "claude".into(),
            remote_control: None,
            rewind: None,
        };
        let codex = || PortablePath::Codex {
            program: "codex".into(),
            shared: false,
        };
        let choices = laid(claude(), "claude", Some(Freedom::Full));
        assert!(choices.sandbox);
        assert_eq!(choices.mode.as_deref(), Some("bypassPermissions"));
        for freedom in [Some(Freedom::Full), None] {
            let choices = laid(codex(), "codex-acp", freedom);
            assert_eq!((choices.sandbox, choices.mode.as_deref()), (false, Some("auto")));
        }
        let opencode = PortablePath::OpenCode {
            program: "opencode".into(),
        };
        assert_eq!(
            laid(opencode, "opencode", Some(Freedom::Full)).freedom,
            Some(Freedom::Edits)
        );
    }
}
