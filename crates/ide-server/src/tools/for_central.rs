//! What the central agent has of the work of other agents (docs/phase-43.md, E626): reading their threads, starting
//! some and writing to those it started. Whose they are stands in the tab as [`LEADER`], a role and no thread, so it
//! holds over every restart and new beginning. What needs the user's leave is for the caller to see to.

use std::path::Path;
use std::sync::Arc;

use ide_agent_core::language::Cancellation;
use ide_agent_host::notices::{masked, step};
use ide_automations::Schedule;
use ide_central::wire::TaskState;
use ide_connectors::rights::{Marks, Role};
use ide_mcp::link::{Hello, Part, Reason};
use ide_mcp::policy::Caller;
use ide_mcp::reading::transcript;
use ide_server_cloud::catalogue;
use ide_thread::Attachment;
use ide_thread::actor::Actor;
use serde_json::{Value, json};
use splat_i18n::t;

use super::calls::{Call, Who, running, thread};
use super::threads::{self, New, State};
use super::{automations, errand};
use crate::automation_book::now;
use crate::hub::Hub;
use crate::sessions;
use crate::tabs::opening::NotOpened;
use crate::tabs::{Tab, Workspace};
use crate::{launching, tab_calls};

/// What the tabs of its threads name as the one that leads them.
pub(crate) const LEADER: &str = "central";
/// How many of its threads work at once; one that waits for the user takes no place.
const PLACES: usize = 3;

/// A thread that got its task.
pub(crate) struct Given {
    pub(crate) tab: String,
    pub(crate) thread: String,
}

/// Why a thread got no task.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NotGiven {
    /// As many as there may be already work.
    Full,
    /// Nothing happened, for this reason.
    Not(String),
    /// Nobody knows whether it did.
    Unclear(String),
}

pub(crate) struct Order<'a> {
    pub(crate) text: &'a str,
    pub(crate) files: Vec<Attachment>,
    /// Whose content its words may hold, which the thread takes over.
    pub(crate) marks: Marks,
    /// Asked right before it takes effect.
    pub(crate) counts: &'a dyn Fn() -> bool,
}

/// Where one of its threads stands.
#[derive(Debug)]
pub(crate) struct Standing {
    /// None where it rests without a session, as after a restart; it goes on with the next message.
    pub(crate) state: Option<TaskState>,
    /// The id the thread has now.
    pub(crate) thread: Option<String>,
    pub(crate) title: String,
    /// What it does, or waits with.
    pub(crate) line: String,
}

fn by(leader: Option<&str>) -> Actor {
    Actor::agent(t("Zentrale"), leader)
}

fn is_led(tab: &Tab) -> bool {
    tab.opened_by.as_ref().and_then(Actor::leader) == Some(LEADER)
}

/// The tab `id` with its workspace, where the central agent started what runs in it.
pub(crate) fn led(hub: &Hub, id: &str) -> Option<(Workspace, Tab)> {
    hub.tabs().tab(id).filter(|(_, tab)| is_led(tab))
}

/// Its tab in which the thread `id` runs now.
pub(crate) fn tab_of(hub: &Hub, id: &str) -> Option<String> {
    let agents = sessions::running(hub.agents())?;
    let session = agents.iter().find(|agent| agent.thread.id().as_str() == id)?.id;
    let kept = hub.tabs().kept();
    let mut tabs = kept.workspaces.iter().flat_map(|workspace| &workspace.tabs);
    let tab = tabs.find(|tab| tab.session == Some(session) && !tab.stopped && is_led(tab))?;
    Some(tab.id.clone())
}

fn session(tab: &Tab) -> Option<u64> {
    tab.session.filter(|_| !tab.stopped)
}

/// None where the tab is gone.
pub(crate) fn standing(hub: &Hub, tab: &str) -> Option<Standing> {
    let (_, tab) = led(hub, tab)?;
    let session = session(&tab);
    let state = session.and_then(|session| threads::session_state(hub, session));
    let agent = session.and_then(|session| sessions::agent(hub.agents(), session));
    let thread = agent.map(|agent| agent.thread);
    let title = thread.as_ref().map(|thread| thread.title().to_owned());
    Some(Standing {
        state: state.map(|state| match state {
            State::Running => TaskState::Running,
            State::Waits => TaskState::Waits,
            State::Failed => TaskState::Failed,
            State::Done => TaskState::Done,
            State::Closed => TaskState::Closed,
        }),
        thread: thread.as_ref().map(|thread| thread.id().to_string()),
        title: title.filter(|title| !title.is_empty()).unwrap_or(tab.title),
        line: thread.map(|thread| masked(step(&thread))).unwrap_or_default(),
    })
}

/// The name of the mode a new thread of `agent` works in, or the thread of `tab` where one is named.
pub(crate) fn mode(hub: &Hub, agent: &str, tab: Option<&str>) -> String {
    let tab = tab.and_then(|tab| led(hub, tab));
    let session = tab.and_then(|(_, tab)| sessions::agent(hub.agents(), session(&tab)?));
    let mode = session.and_then(|agent| agent.thread.mode().map(str::to_owned));
    let Some(mode) = mode.or_else(|| launching::mode_of(hub.tabs(), agent)) else {
        return t("Voreinstellung des Agenten").to_owned();
    };
    let key = catalogue::key(agent);
    let claude = ide_session::modes::claude_table().into_iter();
    let claude = claude.filter(|_| key == "claude").find(|(id, ..)| *id == mode);
    (claude.map(|(_, name, _)| name.to_owned()))
        .or_else(|| ide_session::words::mode(agent, &mode).map(|(name, _)| name.to_owned()))
        .unwrap_or(mode)
}

fn has_place(hub: &Hub) -> Result<(), NotGiven> {
    let kept = hub.tabs().kept();
    let own = kept.workspaces.iter().flat_map(|workspace| &workspace.tabs);
    let own = own.filter(|tab| is_led(tab)).filter_map(session);
    let working = own.filter(|session| threads::session_state(hub, *session) == Some(State::Running));
    if working.count() >= PLACES {
        return Err(NotGiven::Full);
    }
    Ok(())
}

fn not_opened(why: &NotOpened) -> NotGiven {
    let reason = why.reason().to_owned();
    match why {
        NotOpened::Unclear(_) => NotGiven::Unclear(reason),
        _ => NotGiven::Not(reason),
    }
}

/// Starts `agent` on `order` in `workspace`, in the mode the user set for it.
pub(crate) fn start(hub: &Hub, agent: &str, workspace: &Path, order: &Order<'_>) -> Result<Given, NotGiven> {
    let _alone = threads::alone(hub);
    has_place(hub)?;
    if !(order.counts)() {
        return Err(stopped());
    }
    let new = New {
        agent,
        workspace,
        cwd: workspace,
        title: None,
        bounds: None,
        by: by(Some(LEADER)),
    };
    let begun = threads::open(hub, new).map_err(|why| NotGiven::Not(why.into()))?;
    let given = give(hub, begun.session, begun.tab.clone(), order);
    if matches!(given, Err(NotGiven::Not(_))) {
        // A tab without its task would only be in the user's way.
        let closed = tab_calls::close(hub.work(), &begun.tab, &by(None));
        if let ide_wire::Reply::Refused(why) = closed {
            ide_core::diag::report("closing a thread that got no task", why.reason);
        }
    }
    given
}

fn stopped() -> NotGiven {
    NotGiven::Not("The user stopped you.".into())
}

/// Gives the thread of its tab `id` one more `order`, waking it where it rests.
pub(crate) fn go_on(hub: &Hub, id: &str, order: &Order<'_>) -> Result<Given, NotGiven> {
    let _alone = threads::alone(hub);
    let gone = || NotGiven::Not(t("Der Thread ist nicht mehr offen.").to_owned());
    let (_, tab) = led(hub, id).ok_or_else(gone)?;
    let running = session(&tab).filter(|session| threads::session_state(hub, *session).is_some());
    let state = running.and_then(|session| threads::session_state(hub, session));
    if state != Some(State::Running) {
        has_place(hub)?;
    }
    if !(order.counts)() {
        return Err(stopped());
    }
    let session = match running {
        Some(session) => session,
        None => {
            let opened = tab_calls::start(hub.work(), id, None, &by(None)).map_err(|why| not_opened(&why))?;
            opened.session.ok_or_else(gone)?
        }
    };
    give(hub, session, id.to_owned(), order)
}

fn give(hub: &Hub, session: u64, tab: String, order: &Order<'_>) -> Result<Given, NotGiven> {
    let agent = sessions::agent(hub.agents(), session);
    let agent = agent.ok_or_else(|| NotGiven::Not(t("Der Agent endete ohne Antwort.").to_owned()))?;
    let thread = agent.thread.id().to_string();
    if let Some(desk) = hub.connectors().desk() {
        desk.threads().add(&thread, order.marks);
    }
    match threads::send_by(hub, session, (order.text, order.files.clone()), &by(None)) {
        Ok(()) => Ok(Given { tab, thread }),
        Err((why, true)) => Err(NotGiven::Unclear(why.into())),
        Err((why, false)) => Err(NotGiven::Not(why.into())),
    }
}

/// The last `messages` of the open thread `id` in the workspace at `folder`, whose content the caller marks.
pub(crate) fn read(hub: &Hub, folder: &Path, id: &str, messages: u64) -> Result<String, Reason> {
    let agents = running(hub)?;
    let found = thread(hub, id, &agents)?;
    if found.project.folder != folder {
        return Err("There is no open thread with this id in a project you see.".into());
    }
    let most = usize::try_from(messages.clamp(1, 100)).unwrap_or(20);
    if let Some(agent) = found.session.and_then(|id| sessions::agent(hub.agents(), id)) {
        return Ok(transcript(&agent.thread, most));
    }
    // The own agent runs in the app, which alone holds its thread.
    let call = Call {
        hello: Arc::new(Hello {
            thread: None,
            client: None,
            folder: folder.to_owned(),
            proof: None,
        }),
        starter: String::new(),
        tool: ide_mcp::catalog::find("read_thread").ok_or("There is no such tool.")?,
        arguments: json!({"thread": id, "messages": most}),
        cancel: Cancellation::new(),
    };
    let who = Who {
        caller: Caller::Thread,
        role: Role::Central,
        works_for: None,
        key: LEADER.to_owned(),
        name: t("Zentrale").to_owned(),
        cwd: folder.to_owned(),
        home: found.project.clone(),
        session: None,
        leader: LEADER.to_owned(),
        led: false,
        is_guest: false,
    };
    let outcome = errand::carry(hub, &call, &who, &found.project)?;
    let texts = outcome.parts.into_iter().filter_map(|part| match part {
        Part::Text(text) => Some(text),
        Part::Picture { .. } => None,
    });
    let text = texts.collect::<Vec<_>>().join("\n");
    if outcome.failed { Err(text.into()) } else { Ok(text) }
}

/// The automations of the workspace `id` as an agent reads them.
pub(crate) fn automations(hub: &Hub, id: &str) -> Vec<Value> {
    if !hub.automations().are_kept() {
        return Vec::new();
    }
    let mut listed = hub.automations().state().book.listed(0).automations;
    listed.retain(|listed| listed.automation.workspace == id);
    automations::shown(listed)
}

/// When something is due that `arguments` name as `at`, `date` and `days`: once where they name no days.
pub(crate) fn schedule(arguments: &Value) -> Result<Schedule, Reason> {
    let named = automations::schedule(arguments)?.ok_or("Name a time as `at`.")?;
    let is_once = arguments["date"].is_null() && arguments["days"].is_null();
    match named.next(now()).filter(|_| is_once) {
        Some(time) => Ok(Schedule::Once { time }),
        None => Ok(named),
    }
}

/// The same for a report, which comes again and again.
pub(crate) fn repeats(arguments: &Value) -> Result<Schedule, Reason> {
    Ok(automations::schedule(arguments)?.ok_or("Name a time as `at`.")?)
}

/// The seconds since 1970 of a day and a time of this machine, such as `2026-12-31 15:00`.
pub(crate) fn seconds(written: &str) -> Option<i64> {
    let (date, at) = written.trim().split_once([' ', 'T'])?;
    match automations::once(date, automations::clock(at)) {
        Ok(Schedule::Once { time }) => i64::try_from(time).ok(),
        _ => None,
    }
}

pub(crate) fn can_start(agent: &str) -> bool {
    threads::can_start(agent)
}

/// `seconds` since 1970 as a time of this machine.
pub(crate) fn moment(seconds: u64) -> String {
    super::reading::moment_of(seconds)
}
