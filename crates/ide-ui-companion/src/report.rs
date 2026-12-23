//! What this app tells its Dango server about its windows (docs/phase-22.md, stage 5), so the server keeps the
//! workspaces and their tabs when the app is gone, and the commands the server hands on to it. Ids are this app's own
//! under [`LOCAL`]; the server knows the iPhone's and translates.

use ide_companion::{Action, Backing, Forwarded, Kind, Report, ReportedTab, ReportedWorkspace, Status, from_json};
use ide_ui_common::workspace_host::{Trust, Workspace};
use splat_i18n::t;

use crate::host::{extras_host, places_host, summaries_host, terminals_host};
use crate::snapshot::{agent_session, agent_status, masked, shown_workspace, step, workspace_id};
use crate::{Answer, State};

/// What this app's ids start with in what it tells its server, in place of the prefix of its iCloud instance.
pub const LOCAL: &str = "local";

/// This app's windows as its server keeps them.
pub fn report(cx: &State) -> Report {
    cx.modes_reported.set(modes_now());
    let workspaces = (crate::snapshot::shown_here().into_iter()).map(|workspace| reported(cx, workspace));
    Report {
        workspaces: workspaces.collect(),
        companion: cx.wanted.get(),
        accounts: crate::accounts::shown(LOCAL),
    }
}

fn reported(cx: &State, workspace: Workspace) -> ReportedWorkspace {
    let id = workspace_id(cx, LOCAL, workspace);
    let shown = shown_workspace(workspace, &id, "");
    let remote = places_host().remote(workspace);
    let folder = match &remote {
        Some(remote) => remote.base.clone(),
        None => workspace
            .project_root()
            .or_else(|| workspace.project())
            .unwrap_or_default(),
    };
    let unsaved = if folder.as_os_str().is_empty() {
        Vec::new()
    } else {
        summaries_host().unsaved_below(&folder)
    };
    let mut tabs = terminals(workspace, &id);
    tabs.extend(agents(cx, workspace, &id));
    tabs.extend(
        (extras_host().more_sessions(workspace, &id).into_iter()).map(|session| ReportedTab {
            client: session.id,
            kind: session.kind,
            title: session.title,
            detail: session.detail,
            status: session.status,
            agent: session.agent,
            finished: session.finished,
            backing: Backing::Client,
            thread: None,
            modes: Vec::new(),
            command: None,
            tab: None,
        }),
    );
    let listed = if remote.is_none() {
        places_host().listed(workspace)
    } else {
        None
    };
    ReportedWorkspace {
        client: id,
        workspace: listed,
        folder,
        name: shown.name,
        path: shown.path,
        remote: shown.remote,
        trusted: workspace.is_trusted(),
        runs_untrusted: shown.runs_untrusted,
        orders: shown.orders,
        agents: shown.agents,
        git: shown.git,
        ci: shown.ci,
        served: shown.served,
        tabs,
        unsaved,
    }
}

fn terminals(workspace: Workspace, id: &str) -> Vec<ReportedTab> {
    (terminals_host().terminals(workspace).into_iter())
        .map(|terminal| ReportedTab {
            client: format!("{id}-{}", terminal.tab.get()),
            kind: Kind::Terminal,
            title: masked(terminal.title),
            detail: masked(terminal.detail),
            status: terminal.status,
            agent: None,
            finished: 0,
            backing: places_host()
                .server_terminal(workspace, terminal.tab)
                .map_or(Backing::Client, Backing::Terminal),
            thread: None,
            modes: Vec::new(),
            command: None,
            tab: places_host().server_tab(workspace, terminal.tab),
        })
        .collect()
}

fn agents(cx: &State, workspace: Workspace, id: &str) -> Vec<ReportedTab> {
    (ide_ui_agent::of_workspace(&workspace).iter())
        .filter_map(|tab| {
            let thread = tab.view_snapshot();
            let status = agent_status(tab);
            let reason = (status == Status::Failed).then(|| tab.problem_words()).flatten();
            Some(ReportedTab {
                client: agent_session(id, tab)?,
                kind: Kind::Agent,
                title: masked(tab.title()),
                detail: masked(reason.unwrap_or_else(|| step(&thread))),
                status,
                agent: Some(thread.agent().to_owned()),
                finished: ide_ui_agent::finished(tab),
                backing: tab.session_id().map_or(Backing::Client, Backing::Agent),
                command: cx.commands.opened_by(&thread.id().to_string()),
                thread: Some(thread.id().to_string()),
                modes: (ide_ui_agent::modes(tab).into_iter())
                    .map(crate::view::mode_choice)
                    .collect(),
                tab: tab.tab().and_then(|at| places_host().server_tab(workspace, at)),
            })
        })
        .collect()
}

/// A digest of the modes the agent tabs of the shown workspaces offer and run in.
pub(crate) fn modes_now() -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    for workspace in crate::snapshot::shown_here() {
        for tab in ide_ui_agent::of_workspace(&workspace).iter() {
            for mode in ide_ui_agent::modes(tab) {
                (mode.id, mode.checked, mode.enabled).hash(&mut hasher);
            }
        }
    }
    hasher.finish()
}

/// Carries out `action`, a command of the iPhone the server handed on with this app's ids and, where it named it, the
/// iPhone's id `command`, and hands the answer to `done`.
pub fn carry_out_forwarded(
    cx: &State,
    action: &str,
    command: Option<String>,
    done: impl FnOnce(Forwarded) + Send + 'static,
) {
    let Some(action) = from_json::<Action>(action) else {
        return done(Forwarded::refused(t("Die App auf dem Mac kennt diesen Befehl nicht.")));
    };
    let answer = Answer::forwarded(done, command);
    match crate::commands::carried(&action) {
        Ok(images) => crate::commands::execute(cx, LOCAL, &action, images, answer),
        Err(why) => answer.done(Err(why)),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use ide_companion::to_json;

    use super::*;

    #[test]
    fn a_command_the_server_handed_on_is_carried_out_with_this_apps_ids() {
        let stage = crate::testing::stage(Vec::new());
        let (cx, _) = stage.linked("mac");
        let (sent, got) = mpsc::channel();
        let unknown = sent.clone();
        carry_out_forwarded(&cx, "{\"Unknown\":{}}", None, move |answer| {
            let _ = unknown.send(answer);
        });
        assert_eq!(
            got.try_recv().ok(),
            Some(Forwarded::refused(t("Die App auf dem Mac kennt diesen Befehl nicht.")))
        );
        let stop = to_json(&Action::Stop {
            session: format!("{LOCAL}-1-2"),
        });
        carry_out_forwarded(&cx, &stop, None, move |answer| {
            let _ = sent.send(answer);
        });
        assert_eq!(
            got.try_recv().ok(),
            Some(Forwarded::refused(t("Den Thread gibt es auf dem Mac nicht mehr.")))
        );
    }

    #[test]
    fn the_report_says_whether_the_user_wants_the_companion() {
        let _stage = crate::testing::stage(Vec::new());
        let cx = State::default();
        assert_eq!(report(&cx).workspaces.len(), 0);
        assert!(!report(&cx).companion);
        cx.wanted.set(true);
        assert!(report(&cx).companion);
    }
}
