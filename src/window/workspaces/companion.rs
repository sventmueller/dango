//! What the iPhone companion shows of this Mac: every open workspace with its terminals, agent threads and orders.

use std::path::Path;

use ide_companion::{AgentOffer, CiSummary, GitSummary, Kind, Session, Snapshot, Status, Workspace};
use ide_factory::{Condition, Station};
use ide_factory::panel::Row;
use ide_thread::{EntryKind, Lane, Thread};
use ide_ui_common::workspace_host::{AgentStatus, TabKind};

use super::title_of;
use crate::context::AppContext;
use crate::window::WindowController;

/// The workspaces open on this Mac, named `mac`; `prefix` keeps their ids apart from other Macs'.
pub(crate) fn snapshot(cx: &AppContext, mac: &str, prefix: &str) -> Snapshot {
    let mut snapshot = Snapshot {
        mac: mac.to_owned(),
        ..Snapshot::default()
    };
    for controller in &in_sidebar_order(cx) {
        let id = workspace_id(prefix, controller);
        snapshot.workspaces.push(workspace(controller, &id, mac));
        snapshot.sessions.extend(terminals(cx, controller, &id));
        snapshot.sessions.extend(agents(controller, &id));
        if let Some(root) = controller.project_root() {
            snapshot.sessions.extend(orders(cx, &root, &id));
        }
    }
    snapshot
}

/// The open windows in the order of the workspaces panel: each group's members as the panel lists them.
fn in_sidebar_order(cx: &AppContext) -> Vec<objc2::rc::Retained<WindowController>> {
    let mut ordered: Vec<objc2::rc::Retained<WindowController>> = Vec::new();
    for controller in cx.windows().all().iter().filter(|c| !c.is_closed()) {
        for member in super::members(controller) {
            if !ordered.iter().any(|seen| seen.id() == member.id()) {
                ordered.push(member);
            }
        }
        if !ordered.iter().any(|seen| seen.id() == controller.id()) {
            ordered.push(controller.clone());
        }
    }
    ordered
}

/// The id the iPhone knows `controller`'s workspace by.
pub(crate) fn workspace_id(prefix: &str, controller: &WindowController) -> String {
    let run_id = controller.context().companion().run_id();
    format!("{prefix}-{run_id:016x}.{}", controller.id().get())
}

/// The session id of agent tab `tab` of workspace `workspace`, once the tab has its window tab.
pub(crate) fn agent_session(workspace: &str, tab: &ide_ui_agent::AgentTab) -> Option<String> {
    Some(format!("{workspace}-{}", tab.tab()?.get()))
}

/// The tab and title of the terminal of `controller`'s window the iPhone knows as `session`.
pub(crate) fn terminal_of(
    prefix: &str,
    controller: &WindowController,
    session: &str,
) -> Option<(crate::window::TabId, String)> {
    let workspace = workspace_id(prefix, controller);
    controller
        .documents()
        .iter()
        .find(|d| d.kind == TabKind::Terminal && format!("{workspace}-{}", d.id.get()) == session)
        .map(|d| (d.id, d.title()))
}

/// Where agent tab `tab` stands, as the iPhone shows it.
pub(crate) fn agent_status(tab: &ide_ui_agent::AgentTab) -> Status {
    match tab.agent_status() {
        AgentStatus::Running => Status::Running,
        AgentStatus::Waiting => Status::Waiting,
        AgentStatus::Failed => Status::Failed,
        AgentStatus::Idle | AgentStatus::Attention => Status::Idle,
    }
}

fn workspace(controller: &WindowController, id: &str, mac: &str) -> Workspace {
    let remote_of = crate::window::remote_of(controller);
    let base = remote_of
        .as_ref()
        .map_or_else(ide_core::home, |remote| remote.base.clone());
    let agents = ide_ui_agent::agents(&base)
        .iter()
        .map(|agent| AgentOffer {
            id: agent.id().to_owned(),
            name: agent.name().to_owned(),
        })
        .collect();
    let remote = remote_of.map(|remote| remote.target());
    let path = match &remote {
        Some(target) if target.folder.is_empty() => "~".to_owned(),
        Some(target) => target.folder.clone(),
        None => controller.project().map(|p| shown(&p)).unwrap_or_default(),
    };
    Workspace {
        id: id.to_owned(),
        name: title_of(controller),
        path,
        mac: mac.to_owned(),
        remote: remote.map(|target| target.host),
        agents,
        trusted: controller.is_trusted(),
        git: ide_ui_git::summary(controller.context().git(), controller).map(|git| {
            let (ahead, behind) = git.ahead_behind.unwrap_or((0, 0));
            GitSummary {
                branch: git.branch,
                changes: u32::try_from(git.changed).unwrap_or(u32::MAX),
                ahead,
                behind,
            }
        }),
        ci: crate::ci_panel::head_state(controller).map(|(state, word)| CiSummary {
            status: ci_status(state),
            text: word.to_owned(),
        }),
    }
}

/// Where a CI run or job stands, as the iPhone shows it.
pub(crate) fn ci_status(state: ide_ci::State) -> Status {
    match state {
        ide_ci::State::Queued | ide_ci::State::Running => Status::Running,
        ide_ci::State::Failed => Status::Failed,
        ide_ci::State::Manual => Status::Waiting,
        ide_ci::State::Success | ide_ci::State::Cancelled | ide_ci::State::Skipped | ide_ci::State::Neutral => {
            Status::Idle
        }
    }
}

/// `path` with the home folder as `~`, as the sidebar shows folders.
fn shown(path: &Path) -> String {
    match std::env::var_os("HOME").and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

fn terminals(cx: &AppContext, controller: &WindowController, workspace: &str) -> Vec<Session> {
    controller
        .documents()
        .iter()
        .filter(|d| d.kind == TabKind::Terminal)
        .map(|document| {
            let shell = cx.terminals().shell_of_tab(document.id);
            let red = document
                .status_colour()
                .is_some_and(|c| *c == *objc2_app_kit::NSColor::systemRedColor());
            let (status, detail) = match shell {
                _ if red => (Status::Waiting, String::new()),
                Some((Some(command), _, _)) => (Status::Running, command),
                // 130 is the shell's code for a command stopped with Ctrl-C, which the user asked for.
                Some((None, Some(code), folder)) if code != 0 && code != 130 => (Status::Failed, shown(&folder)),
                Some((None, _, folder)) => (Status::Idle, shown(&folder)),
                None => (Status::Idle, String::new()),
            };
            Session {
                id: format!("{workspace}-{}", document.id.get()),
                workspace: workspace.to_owned(),
                kind: Kind::Terminal,
                title: document.title(),
                detail,
                status,
                agent: None,
            }
        })
        .collect()
}

fn agents(controller: &WindowController, workspace: &str) -> Vec<Session> {
    ide_ui_agent::of_workspace(controller)
        .iter()
        .filter_map(|tab| {
            let thread = tab.view_snapshot();
            let status = agent_status(tab);
            let reason = (status == Status::Failed).then(|| tab.problem_words()).flatten();
            Some(Session {
                id: agent_session(workspace, tab)?,
                workspace: workspace.to_owned(),
                kind: Kind::Agent,
                title: tab.title(),
                detail: reason.unwrap_or_else(|| step(&thread)),
                status,
                agent: Some(thread.agent().to_owned()),
            })
        })
        .collect()
}

/// The request the thread waits on, else the last tool it called.
fn step(thread: &Thread) -> String {
    if let Some(entry) = thread.pending_requests().first() {
        return match &entry.kind {
            EntryKind::PermissionRequest(request) => request.title.clone().unwrap_or_else(|| request.tool_name.clone()),
            _ => String::new(),
        };
    }
    thread
        .entries(&Lane::Main)
        .iter()
        .rev()
        .find_map(|entry| match &entry.kind {
            EntryKind::ToolCall(call) => Some(call.title.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn orders(cx: &AppContext, root: &Path, workspace: &str) -> Vec<Session> {
    let Some(panel) = cx.leitstand().panel(root) else {
        return Vec::new();
    };
    panel
        .groups()
        .iter()
        .flat_map(|(_, rows)| rows)
        .filter_map(|row| order(row, workspace))
        .collect()
}

fn order(row: &Row, workspace: &str) -> Option<Session> {
    let status = match row.condition() {
        _ if row.station() == Station::Done => Status::Idle,
        Condition::Running => Status::Running,
        Condition::Waiting(_) => Status::Waiting,
        Condition::Paused(_) => Status::Idle,
        Condition::Failed(_) => Status::Failed,
        Condition::Aborted => return None,
    };
    Some(Session {
        id: format!("{workspace}-order-{}", row.id()),
        workspace: workspace.to_owned(),
        kind: Kind::Order,
        title: row.title().to_owned(),
        detail: ide_leitstand::model::words::status(row.station(), row.condition(), row.held()),
        status,
        agent: row.agent().map(str::to_owned),
    })
}
