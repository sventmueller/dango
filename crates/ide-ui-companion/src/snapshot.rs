//! What the iPhone companion shows of this Mac: every open workspace with its terminals, agent threads and what else
//! the app lists there.

use std::path::Path;

use ide_companion::{AgentOffer, Kind, Session, Snapshot, Status, Workspace as Shown};
use ide_ui_common::workspace_host::{AgentStatus, Trust, Workspace};

use crate::{State, host};

/// The workspaces open on this Mac, named `mac`; `prefix` keeps their ids apart from other Macs'.
pub fn snapshot(cx: &State, mac: &str, prefix: &str) -> Snapshot {
    let mut snapshot = Snapshot {
        mac: mac.to_owned(),
        app: ide_core::identity::identity().name.clone(),
        sealed: true,
        ..Snapshot::default()
    };
    for workspace in shown_here() {
        let id = workspace_id(cx, prefix, workspace);
        snapshot.workspaces.push(shown_workspace(workspace, &id, mac));
        snapshot.sessions.extend(terminals(workspace, &id));
        snapshot.sessions.extend(agents(workspace, &id));
        snapshot.sessions.extend(host().more_sessions(workspace, &id));
    }
    snapshot.accounts = crate::accounts::shown(prefix);
    snapshot
}

/// The open workspaces this Mac shows the iPhone: all but the remote ones whose server there shows them itself.
pub(crate) fn shown_here() -> Vec<Workspace> {
    let mut workspaces = host().workspaces();
    workspaces.retain(|workspace| !host().published(*workspace));
    workspaces
}

/// The id the iPhone knows `workspace` by, `prefix` starting this Mac's ids.
pub fn workspace_id(cx: &State, prefix: &str, workspace: Workspace) -> String {
    format!("{prefix}-{:016x}.{}", cx.run_id(), workspace.id().get())
}

/// The session id of agent tab `tab` of workspace `workspace`, once the tab has its window tab.
pub(crate) fn agent_session(workspace: &str, tab: &ide_ui_agent::AgentTab) -> Option<String> {
    Some(format!("{workspace}-{}", tab.tab()?.get()))
}

/// Where agent tab `tab` stands, as the iPhone shows it.
pub fn agent_status(tab: &ide_ui_agent::AgentTab) -> Status {
    match tab.agent_status() {
        AgentStatus::Running => Status::Running,
        AgentStatus::Waiting => Status::Waiting,
        AgentStatus::Failed => Status::Failed,
        AgentStatus::Idle | AgentStatus::Attention => Status::Idle,
    }
}

pub(crate) fn shown_workspace(workspace: Workspace, id: &str, mac: &str) -> Shown {
    let remote = host().remote(workspace);
    let base = remote
        .as_ref()
        .map_or_else(ide_core::home, |remote| remote.base.clone());
    let agents = ide_ui_agent::agents(&base)
        .iter()
        .filter(|agent| agent.offered())
        .map(|agent| AgentOffer {
            id: agent.id().to_owned(),
            name: agent.name().to_owned(),
        })
        .collect();
    let path = match &remote {
        Some(remote) if remote.folder.is_empty() => "~".to_owned(),
        Some(remote) => remote.folder.clone(),
        None => workspace.project().map(|p| shown(&p)).unwrap_or_default(),
    };
    Shown {
        id: id.to_owned(),
        name: host().title(workspace),
        path,
        mac: mac.to_owned(),
        remote: remote.map(|remote| remote.host),
        agents,
        trusted: workspace.is_trusted(),
        runs_untrusted: host().runs_untrusted(),
        orders: host().orders(),
        git: host().git(workspace),
        ci: host().ci(workspace),
        served: host().served(workspace),
    }
}

/// `path` with the home folder as `~`, as the sidebar shows folders.
pub fn shown(path: &Path) -> String {
    match std::env::var_os("HOME").and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

fn terminals(workspace: Workspace, id: &str) -> Vec<Session> {
    host()
        .terminals(workspace)
        .into_iter()
        .map(|terminal| Session {
            id: format!("{id}-{}", terminal.tab.get()),
            workspace: id.to_owned(),
            kind: Kind::Terminal,
            title: masked(terminal.title),
            detail: masked(terminal.detail),
            status: terminal.status,
            agent: None,
            finished: 0,
        })
        .collect()
}

fn agents(workspace: Workspace, id: &str) -> Vec<Session> {
    ide_ui_agent::of_workspace(&workspace)
        .iter()
        .filter_map(|tab| {
            let thread = tab.view_snapshot();
            let status = agent_status(tab);
            let reason = (status == Status::Failed).then(|| tab.problem_words()).flatten();
            Some(Session {
                id: agent_session(id, tab)?,
                workspace: id.to_owned(),
                kind: Kind::Agent,
                title: masked(tab.title()),
                detail: masked(reason.unwrap_or_else(|| step(&thread))),
                status,
                agent: Some(thread.agent().to_owned()),
                finished: ide_ui_agent::finished(tab),
            })
        })
        .collect()
}

pub(crate) use ide_agent_host::notices::{masked, step};

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use ide_core::redact::MASK;
    use ide_thread::{EntryKind, Lane, PermissionRequest, RequestState, Thread, ThreadId, Update};

    use super::*;

    #[test]
    fn the_step_of_an_agent_and_a_terminal_command_are_masked() {
        let mut thread = Thread::new(ThreadId::from("t"), "claude", "/work");
        let asked = EntryKind::PermissionRequest(PermissionRequest {
            request_id: "r".into(),
            tool_call: None,
            tool_name: "Bash".into(),
            title: Some("curl -H 'Authorization: Bearer abcdefghijklmnop'".into()),
            description: None,
            reason: None,
            blocked_path: None,
            input: serde_json::Value::Null,
            options: Vec::new(),
            default_to_no: false,
            state: RequestState::Pending,
        });
        thread.apply(Update::Put {
            lane: Lane::Main,
            key: None,
            at: SystemTime::now(),
            entry: asked,
        });
        let detail = masked(step(&thread));
        assert!(
            detail.contains(MASK) && !detail.contains("abcdefghijklmnop"),
            "{detail}"
        );
        assert_eq!(
            masked("PGPASSWORD=hunter22 psql".into()),
            format!("PGPASSWORD={MASK} psql")
        );
        assert_eq!(masked("cargo test".into()), "cargo test");
    }

    #[test]
    fn a_remote_workspace_whose_server_shows_it_itself_is_left_out() {
        use crate::testing::{Room, stage};
        let root = crate::testing::scratch("snapshot-published");
        let stage = stage(vec![
            Room::new(1, Some(&root)),
            Room::new(2, Some(&root)).remote(),
            Room::new(3, Some(&root)).published(),
        ]);
        let shown: Vec<u64> = shown_here().iter().map(|w| w.id().get()).collect();
        assert_eq!(shown, [1, 2]);
        drop(stage);
    }
}
