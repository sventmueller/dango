//! Who calls and what about, and whether the user has to agree first.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_agent_core::language::Cancellation;
use ide_companion::Kind;
use ide_connectors::rights::Role;
use ide_mcp::catalog::{Group, Tool};
use ide_mcp::link::{Hello, Outcome, Reason};
use ide_mcp::policy::{self, Ask, Caller, Permit};
use ide_server_cloud::{catalogue, snapshot};
use serde_json::Value;

use super::{
    allow, asking, code, connectors, effects, errand, mac, order_services, permits, reading, taken_back, telling,
    threads, words,
};
use crate::automation_rights::Own;
use crate::hub::Hub;
use crate::sessions::{self, Agent};
use crate::tabs::{Tab, Workspace};
pub(super) use crate::tool_book::{Project, Who};

/// A call of an agent; its error is the reason in English, as the agent reads it.
pub(super) struct Call {
    pub(super) hello: Arc<Hello>,
    /// The process that started the program of an agent outside.
    pub(super) starter: String,
    pub(super) tool: &'static Tool,
    pub(super) arguments: Value,
    pub(super) cancel: Cancellation,
}

impl Call {
    pub(super) fn text(&self, name: &str) -> &str {
        (self.arguments.get(name)).and_then(Value::as_str).unwrap_or_default()
    }

    /// Ends a call its agent no longer waits for, asked right before it takes effect.
    pub(super) fn go_on(&self) -> Result<(), Reason> {
        if self.cancel.is_cancelled() {
            return Err(asking::CANCELLED.into());
        }
        Ok(())
    }

    pub(super) fn number(&self, name: &str) -> Option<u64> {
        self.arguments.get(name)?.as_u64()
    }
}

impl Project {
    fn of(hub: &Hub, workspace: &Workspace) -> Option<Project> {
        (workspace.trusted && workspace.remote.is_none()).then(|| Project {
            id: (hub.companion().identity().ids()).workspace(&workspace.folder),
            folder: workspace.folder.clone(),
            name: called(hub, &workspace.folder),
            client: workspace.live.as_ref().map(|live| live.connection),
        })
    }
}

fn called(hub: &Hub, folder: &Path) -> String {
    let alike = |other: &Workspace| other.folder != folder && other.folder.file_name() == folder.file_name();
    match folder.file_name() {
        Some(name) if !hub.tabs().kept().workspaces.iter().any(alike) => name.to_string_lossy().into_owned(),
        _ => folder.display().to_string(),
    }
}

/// A thread with the project it is in.
pub(super) struct Found {
    pub(super) project: Project,
    pub(super) tab: Tab,
    /// The server's session of it, where one runs.
    pub(super) session: Option<u64>,
}

/// Every open project.
pub(super) fn projects(hub: &Hub) -> Vec<Project> {
    let kept = hub.tabs().kept();
    (kept.workspaces.iter())
        .filter_map(|workspace| Project::of(hub, workspace))
        .collect()
}

/// The sessions that run, with their threads.
pub(super) fn running(hub: &Hub) -> Result<Vec<Agent>, Reason> {
    sessions::running(hub.agents()).ok_or_else(|| "The server does not answer now; try again later.".into())
}

/// The tab of `thread`, which its session or the client that shows it names.
fn tab_of(hub: &Hub, thread: &str, session: Option<u64>) -> Option<(Workspace, Tab)> {
    let shown = |tab: &Tab| (tab.client.as_ref()).and_then(|client| client.thread.as_deref()) == Some(thread);
    let kept = hub.tabs().kept();
    kept.workspaces.into_iter().find_map(|workspace| {
        let tab = (workspace.tabs.iter())
            .filter(|tab| tab.kind == Kind::Agent)
            .find(|tab| (session.is_some() && tab.session == session) || shown(tab))?
            .clone();
        Some((workspace, tab))
    })
}

fn session_of(thread: &str, agents: &[Agent]) -> Option<u64> {
    (agents.iter())
        .find(|agent| agent.thread.id().as_str() == thread)
        .map(|agent| agent.id)
}

/// Whether a tab shows the thread `id`, which else may be an earlier one of a project.
pub(super) fn is_open(hub: &Hub, id: &str, agents: &[Agent]) -> bool {
    tab_of(hub, id, session_of(id, agents)).is_some()
}

/// The open thread `id`, in a project the user trusts.
pub(super) fn thread(hub: &Hub, id: &str, agents: &[Agent]) -> Result<Found, Reason> {
    let session = session_of(id, agents);
    let (workspace, tab) = tab_of(hub, id, session).ok_or("There is no open thread with this id.")?;
    let project = Project::of(hub, &workspace).ok_or_else(gone)?;
    // The client that shows a session may name its thread by an id of its own.
    let session = session.or_else(|| tab.session.filter(|id| agents.iter().any(|agent| agent.id == *id)));
    Ok(Found { project, tab, session })
}

impl Found {
    /// The id the server's own commands name the thread by; none for one nobody shows any more.
    pub(super) fn named(&self, hub: &Hub) -> Option<String> {
        let ids = hub.companion().identity().ids();
        let shown = || self.tab.client.as_ref().map(|client| ids.client(&client.client));
        (self.session.map(|session| ids.agent(session)))
            .or_else(|| self.tab.kept().then(|| ids.tab(&self.tab.id)))
            .or_else(shown)
    }
}

fn gone() -> Reason {
    "There is no such open workspace; list them with `workspaces`.".into()
}

/// The innermost open project that holds `folder`; none holds the one the server keeps for itself.
fn around(hub: &Hub, folder: &Path) -> Option<Project> {
    if hub.tabs().is_apart(folder) {
        return None;
    }
    (projects(hub).into_iter())
        .filter(|project| folder.starts_with(real(&project.folder)))
        .max_by_key(|project| project.folder.components().count())
}

fn real(folder: &Path) -> PathBuf {
    folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf())
}

/// Who greeted with `hello`, one outside as started by `starter`.
pub(super) fn who(hub: &Hub, hello: &Hello, starter: &str, agents: &[Agent]) -> Result<Who, Reason> {
    match &hello.thread {
        Some(id) => inside(hub, id, agents),
        None => outside(hub, hello, starter),
    }
}

fn inside(hub: &Hub, id: &str, agents: &[Agent]) -> Result<Who, Reason> {
    let agent = agents.iter().find(|agent| agent.thread.id().as_str() == id);
    let shown = tab_of(hub, id, agent.map(|agent| agent.id));
    let behind = shown.as_ref().and_then(|(_, tab)| tab.session);
    let agent = agent.or_else(|| agents.iter().find(|agent| Some(agent.id) == behind));
    if agent.is_none() && shown.is_none() {
        return Err("Your thread is no longer open.".into());
    }
    // Not from the program, which could name another folder than the session's.
    let works = agent.map(|agent| agent.thread.cwd().to_path_buf());
    let home = match (&shown, &works) {
        (Some((workspace, _)), _) => Project::of(hub, workspace),
        (None, Some(folder)) => around(hub, &real(folder)),
        (None, None) => None,
    };
    let home = home.ok_or("The user does not trust this folder.")?;
    let tab = shown.map(|(_, tab)| tab);
    let works_for = works_for(hub, agent.map(|agent| agent.id), tab.as_ref());
    let opened_elsewhere = |tab: &Tab| tab.opened_by.as_ref().is_some_and(|by| by.linked_server().is_some());
    let is_guest = tab.as_ref().is_some_and(opened_elsewhere) || crate::linked::is_from_elsewhere(hub, id);
    let titles = [
        agent.map(|agent| agent.thread.title().to_owned()),
        tab.as_ref().map(|tab| tab.title.clone()),
        agent.map(|agent| catalogue::name(agent.thread.agent())),
    ];
    Ok(Who {
        caller: Caller::Thread,
        role: works_for.as_ref().map_or(Role::Thread, |_| Role::Automation),
        works_for,
        key: id.to_owned(),
        name: (titles.into_iter().flatten())
            .find(|title| !title.is_empty())
            .unwrap_or_default(),
        cwd: works.unwrap_or_else(|| home.folder.clone()),
        home,
        session: agent.map(|agent| agent.id),
        leader: (tab.as_ref().map(|tab| tab.id.clone()))
            .filter(|tab| !tab.is_empty())
            .unwrap_or_else(|| id.to_owned()),
        led: tab.is_some_and(|tab| tab.opened_by.is_some_and(|by| by.leader().is_some())),
        is_guest,
    })
}

/// The automation the agent of `session`, shown in `tab`, works for, itself or as one started by such an agent.
fn works_for(hub: &Hub, session: Option<u64>, tab: Option<&Tab>) -> Option<Arc<Own>> {
    let leader = tab.and_then(|tab| tab.opened_by.as_ref()?.leader().map(str::to_owned));
    let automations = hub.automations().state();
    let working = (automations.working.iter())
        .find(|working| Some(working.session) == session || leader.as_deref() == Some(working.tab.as_str()));
    working.map(|working| Arc::clone(&working.own))
}

fn outside(hub: &Hub, hello: &Hello, starter: &str) -> Result<Who, Reason> {
    let client = hello.client.clone().unwrap_or_default();
    let folder = real(&hello.folder);
    let home = around(hub, &folder).ok_or_else(|| {
        format!(
            "{} is not open as a trusted project in {}; ask the user to open it there.",
            folder.display(),
            ide_product::NAME
        )
    })?;
    let harness = (ide_mcp::harness::Harness::ALL.into_iter()).find(|harness| harness.id() == client);
    let key = format!("outside {client} {starter} {}", home.folder.display());
    Ok(Who {
        caller: Caller::Outside,
        role: Role::Outside,
        works_for: None,
        name: harness.map_or(client, |harness| harness.name().to_owned()),
        leader: key.clone(),
        key,
        cwd: folder,
        home,
        session: None,
        led: false,
        is_guest: false,
    })
}

/// The project a call is about: the one it names, that of the thread, terminal or order it names, else its own.
fn about(hub: &Hub, call: &Call, who: &Who, agents: &[Agent]) -> Result<Project, Reason> {
    let named = call.text("thread");
    if call.tool.name == "read_thread" && !is_open(hub, named, agents) {
        return in_workspace(hub, call, who);
    }
    if !named.is_empty() {
        return thread(hub, named, agents).map(|found| found.project);
    }
    let session = ["terminal", "order"]
        .into_iter()
        .map(|name| call.text(name))
        .find(|id| !id.is_empty());
    let workspace = match session {
        Some(session) => {
            let shown = snapshot::snapshot(hub, agents, &hub.companion().identity());
            let found = shown.sessions.into_iter().find(|shown| shown.id == session);
            found
                .ok_or("There is nothing with this id; list the ids with `workspaces`.")?
                .workspace
        }
        None => return in_workspace(hub, call, who),
    };
    project(hub, &workspace)
}

fn in_workspace(hub: &Hub, call: &Call, who: &Who) -> Result<Project, Reason> {
    match call.text("workspace") {
        "" => Ok(who.home.clone()),
        workspace => project(hub, workspace),
    }
}

fn project(hub: &Hub, id: &str) -> Result<Project, Reason> {
    (projects(hub).into_iter())
        .find(|project| project.id == id)
        .ok_or_else(gone)
}

pub(super) fn carry_out(hub: &Arc<Hub>, call: &Call) -> Outcome {
    decide(hub, call).unwrap_or_else(Outcome::failed)
}

fn decide(hub: &Arc<Hub>, call: &Call) -> Result<Outcome, Reason> {
    let agents = running(hub)?;
    let who = who(hub, &call.hello, &call.starter, &agents)?;
    if who.is_guest && matches!(call.tool.group, Group::Connectors | Group::Agents | Group::Mac) {
        return Err(
            "This thread works for another server, so it may use no connectors, no other agents and no apps.".into(),
        );
    }
    let project = about(hub, call, &who, &agents)?;
    // Whoever asks the user first for what nobody can carry out wastes the answer.
    let needs_app =
        (errand::needs_app(call.tool.group) && !code::reads(call.tool)) || reading::needs_app(hub, call, &agents);
    if needs_app {
        errand::app(hub, &project).ok_or_else(|| errand::missing(call.tool.group))?;
    }
    let own = who.home.id == project.id;
    let mut call = Asked {
        call,
        seen: effects::Seen::Nothing,
    };
    match policy::ask(call.call.tool.group, who.caller, own) {
        Ask::Never => {}
        // The user is asked about the whole of such an order anyway.
        Ask::Once(_) if order_services::asks(call.call) => {}
        Ask::Once(permit) if !who.is_guest && permits().allows(&project.folder, permit) => {}
        Ask::Once(permit) => allow_for_good(hub, call.call, (&who, &project), permit)?,
        Ask::EveryTime => call.seen = effects::agree(hub, call.call, &who, &project)?,
    }
    run(hub, &call, &who, &project)
}

/// A call the user agreed to where that was needed.
pub(super) struct Asked<'a> {
    pub(super) call: &'a Call,
    /// What the user agreed to as it was then.
    pub(super) seen: effects::Seen,
}

fn allow_for_good(hub: &Hub, call: &Call, (who, project): (&Who, &Project), permit: Permit) -> Result<(), Reason> {
    let mut question = words::once(permit, who, project);
    question.always = question.always.filter(|_| !who.is_guest);
    let since = taken_back(hub);
    if asking::ask(hub, (who, project), call.tool.name, question, &call.cancel)? == asking::Agreed::Always {
        allow(hub, since, |permits| permits.allow(&project.folder, permit));
    }
    Ok(())
}

fn run(hub: &Arc<Hub>, asked: &Asked<'_>, who: &Who, project: &Project) -> Result<Outcome, Reason> {
    asked.call.go_on()?;
    match asked.call.tool.group {
        Group::Read => reading::run(hub, asked.call, who, project).map(Outcome::text),
        Group::Notify => telling::run(hub, asked.call, who).map(Outcome::text),
        Group::Agents => threads::run(hub, asked.call, who, project).map(Outcome::text),
        Group::Effects => effects::run(hub, asked, who, project).map(Outcome::text),
        Group::Connectors => connectors::run(hub, asked.call, who),
        Group::Mac => mac::run(hub, asked.call, who),
        Group::Code if code::reads(asked.call.tool) => code::run(hub, asked.call, who, project),
        Group::Show | Group::Code | Group::CodeChanges | Group::Browser | Group::Running => {
            errand::carry(hub, asked.call, who, project)
        }
    }
}
