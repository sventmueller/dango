use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ide_companion::{Backing, Device, Kind, Outcome};

use super::*;
use crate::cloud::snapshot::tests::{
    agent, claude_stand_in, identity, open_terminal, report, start_claude, start_launch, tab,
};
use ide_core::testing::eventually;

fn gone_text() -> Handled {
    gone()
}

fn mac() -> Identity {
    identity(Device::Mac)
}

/// A hub whose client shows `/w/app` with a terminal and an agent tab.
fn shown_hub() -> Arc<Hub> {
    let hub = Hub::new("9.9.9", |_| {});
    hub.tabs().report(
        1,
        report(vec![
            tab("t-1", Kind::Terminal, Backing::Terminal(999)),
            tab("a-1", Kind::Agent, Backing::Agent("conv-1".into())),
        ]),
    );
    hub
}

fn carry(hub: &Hub, identity: &Identity, agents: &[Agent], action: &Action) -> Handled {
    carry_out(hub, identity, agents, action, Vec::new())
}

#[test]
fn what_a_client_has_open_goes_to_that_client_under_its_own_ids() {
    let hub = shown_hub();
    let ids = mac().ids();
    let agents = vec![agent(5, "claude", "/w/app", Some("conv-1"), "Fix")];
    let push = Action::Push {
        workspace: ids.workspace(Path::new("/w/app")),
        head: "h".into(),
    };
    assert_eq!(
        carry(&hub, &mac(), &agents, &push),
        Handled::Forward {
            connection: 1,
            action: Action::Push {
                workspace: "local-app".into(),
                head: "h".into()
            }
        }
    );
    let configure = Action::Configure {
        session: ids.agent(5),
        model: Some("opus".into()),
        effort: None,
    };
    let Handled::Forward { action, .. } = carry(&hub, &mac(), &agents, &configure) else {
        panic!("a shown session's picker is its client's");
    };
    assert_eq!(action.target(), "a-1");
}

#[test]
fn the_server_closes_a_terminal_a_client_shows() {
    let hub = shown_hub();
    let close = Action::Close {
        session: mac().ids().terminal(999),
    };
    assert_eq!(carry(&hub, &mac(), &[], &close), Handled::Done);
    let tabs = hub.tabs().kept().workspaces[0].tabs.clone();
    assert!(
        tabs.iter().all(|tab| tab.backing != Backing::Terminal(999)),
        "and its tab goes (E438)"
    );
}

#[test]
fn without_a_client_the_server_says_why_it_cannot() {
    let hub = Hub::new("9.9.9", |_| {});
    let ids = mac().ids();
    let push = Action::Push {
        workspace: ids.workspace(Path::new("/w/app")),
        head: "h".into(),
    };
    let closed = refused(t("Der Arbeitsbereich ist auf dem Server nicht mehr offen."));
    assert_eq!(carry(&hub, &identity(Device::Linux), &[], &push), closed);
    assert_eq!(carry(&hub, &mac(), &[], &push), closed);
    let commit = Action::Commit {
        workspace: ids.agent(4),
        message: "m".into(),
        head: "h".into(),
    };
    assert_eq!(carry(&hub, &mac(), &[], &commit), gone_text());
    let watch = Action::Watch {
        sessions: vec![ids.terminal(1)],
    };
    assert_eq!(carry(&hub, &mac(), &[], &watch), Handled::Silent);
}

#[test]
fn sessions_and_terminals_the_server_no_longer_runs_are_gone() {
    let hub = Hub::new("9.9.9", |_| {});
    let ids = mac().ids();
    let (agent, terminal) = (ids.agent(4), ids.terminal(4));
    let actions = [
        Action::Prompt {
            session: agent.clone(),
            text: "hi".into(),
            images: Vec::new(),
        },
        Action::Stop { session: agent.clone() },
        Action::StopTask {
            session: agent.clone(),
            task: "t".into(),
        },
        Action::Answer {
            session: agent.clone(),
            entry: 1,
            choice: "p0".into(),
            text: None,
            answers: Vec::new(),
            token: "x".into(),
        },
        Action::Configure {
            session: agent.clone(),
            model: None,
            effort: None,
        },
        Action::Fetch(Want::Changes { session: agent.clone() }),
        Action::Fetch(Want::CheckpointDiff {
            session: agent.clone(),
            checkpoint: "1".into(),
            file: "a.rs".into(),
        }),
        Action::Restore {
            session: agent.clone(),
            checkpoint: "1".into(),
            head: String::new(),
        },
        Action::TypeLine {
            session: terminal.clone(),
            text: "ls".into(),
            running: None,
        },
        Action::Interrupt {
            session: terminal.clone(),
        },
        Action::Fetch(Want::Terminal {
            session: terminal.clone(),
        }),
    ];
    for action in &actions {
        assert_eq!(carry(&hub, &mac(), &[], action), gone_text(), "{action:?}");
    }
    for session in [terminal, agent] {
        assert_eq!(
            carry(&hub, &mac(), &[], &Action::Close { session }),
            Handled::Done,
            "one already gone counts as closed"
        );
    }
}

/// Types `text` into terminal `session` as the iPhone does, saying what runs in front as the server sees it now.
fn type_line_in(hub: &Hub, session: &str, text: &str) -> Handled {
    let ids = mac().ids();
    let mut handled = gone_text();
    eventually(Duration::from_secs(30), "the terminal took the line", || {
        let running = tail(hub, &ids, session).and_then(|tail| tail.running);
        let action = Action::TypeLine {
            session: session.to_owned(),
            text: text.into(),
            running,
        };
        handled = carry(hub, &mac(), &[], &action);
        handled == Handled::Done
    });
    handled
}

#[test]
fn the_servers_own_terminal_takes_lines_and_ctrl_c_and_shows_its_tail() {
    let dir = ide_core::testing::Scratch::new("carry-terminal");
    let hub = Hub::new("9.9.9", |_| {});
    let id = open_terminal(&hub, dir.path(), "exec cat");
    let ids = mac().ids();
    let session = ids.terminal(id);
    assert_eq!(type_line_in(&hub, &session, "hello"), Handled::Done);
    let mut lines = Vec::new();
    eventually(Duration::from_secs(30), "the typed line shows", || {
        lines = tail(&hub, &ids, &session).map(|tail| tail.lines).unwrap_or_default();
        lines.iter().any(|line| line.contains("hello"))
    });
    assert!(
        !lines.last().is_some_and(|line| line.trim().is_empty()),
        "no blank lines at the end"
    );
    let elsewhere = Action::TypeLine {
        session: session.clone(),
        text: "ls".into(),
        running: Some("no-such-program-runs".into()),
    };
    assert_eq!(
        carry(&hub, &mac(), &[], &elsewhere),
        refused(t("Im Terminal läuft inzwischen etwas anderes."))
    );
    let fetched = carry(
        &hub,
        &mac(),
        &[],
        &Action::Fetch(Want::Terminal {
            session: session.clone(),
        }),
    );
    assert!(matches!(fetched, Handled::Detail(Detail::Text(_))), "{fetched:?}");
    let interrupt = Action::Interrupt {
        session: session.clone(),
    };
    assert_eq!(carry(&hub, &mac(), &[], &interrupt), Handled::Done);
    hub.tabs().opened(
        dir.path(),
        crate::tabs::Tab::new(Kind::Terminal, "sh", Backing::Terminal(id), None, None),
    );
    let close = Action::Close {
        session: session.clone(),
    };
    assert_eq!(carry(&hub, &mac(), &[], &close), Handled::Done);
    assert!(tail(&hub, &ids, &session).is_none(), "closed");
    assert!(hub.tabs().kept().workspaces.is_empty(), "its tab went with it");
}

#[test]
fn the_servers_own_session_takes_stops_and_refuses_answers_nothing_waits_for() {
    let dir = ide_core::testing::Scratch::new("carry-session");
    let hub = Hub::new("9.9.9", |_| {});
    let id = start_claude(&hub, dir.path());
    let ids = mac().ids();
    let session = ids.agent(id);
    let agents = state::agents(&hub);
    assert_eq!(agents.iter().map(|agent| agent.id).collect::<Vec<_>>(), [id]);
    let stop = Action::Stop {
        session: session.clone(),
    };
    assert_eq!(carry(&hub, &mac(), &agents, &stop), Handled::Done);
    let answer = Action::Answer {
        session: session.clone(),
        entry: 1,
        choice: "p0".into(),
        text: None,
        answers: Vec::new(),
        token: "x".into(),
    };
    assert_eq!(
        carry(&hub, &mac(), &agents, &answer),
        refused(t("Die Anfrage wartet nicht mehr."))
    );
    let configure = Action::Configure {
        session: session.clone(),
        model: Some("no-such-model".into()),
        effort: None,
    };
    assert_eq!(
        carry(&hub, &mac(), &agents, &configure),
        refused(t("Der Agent bietet diese Wahl nicht mehr an."))
    );
    hub.tabs().opened(
        dir.path(),
        crate::tabs::Tab::new(Kind::Agent, "Claude", Backing::Agent(String::new()), None, Some(id)),
    );
    let close = Action::Close { session };
    assert_eq!(carry(&hub, &mac(), &agents, &close), Handled::Done);
    assert!(state::agents(&hub).is_empty(), "the session ended");
    assert!(hub.tabs().kept().workspaces.is_empty(), "its tab went with it");
}

#[test]
fn a_switch_of_accounts_goes_to_the_client_that_offers_them_and_leaves_with_it() {
    let hub = Hub::new("9.9.9", |_| {});
    let target = ide_companion::Accounts::target_of(&mac().ids().prefix);
    let switch = Action::UseAccount {
        target: target.clone(),
        agent: "claude".into(),
        account: "work".into(),
    };
    assert!(
        matches!(carry(&hub, &mac(), &[], &switch), Handled::Refused(_)),
        "no client offers accounts"
    );
    let mut offered = report(Vec::new());
    offered.accounts = Some(ide_companion::Accounts {
        target: "local-accounts".into(),
        agents: Vec::new(),
    });
    hub.tabs().report(2, offered);
    let snapshot = crate::cloud::snapshot::snapshot(&hub, &[], &mac());
    assert_eq!(snapshot.accounts.map(|accounts| accounts.target), Some(target.clone()));
    assert_eq!(
        carry(&hub, &mac(), &[], &switch),
        Handled::Forward {
            connection: 2,
            action: Action::UseAccount {
                target: "local-accounts".into(),
                agent: "claude".into(),
                account: "work".into(),
            }
        }
    );
    hub.tabs().report(3, report(Vec::new()));
    assert!(
        hub.tabs().kept().accounts.is_some(),
        "another client without accounts leaves them"
    );
    hub.tabs().client_gone(2);
    assert!(matches!(
        carry(&hub, &mac(), &[], &ide_companion::Action::ReadUsage { target }),
        Handled::Refused(_)
    ));
}

/// A hub whose list answers trust questions from memory, for the iPhone's commands about the list.
fn listing_hub() -> Arc<Hub> {
    let hub = Hub::new("9.9.9", |_| {});
    hub.tabs()
        .use_trust(Arc::new(crate::tabs::workspace_list::Remembered::default()));
    hub
}

fn on_list(hub: &Hub, home: &Path, action: &Action) -> Option<Handled> {
    crate::cloud::list::carry_out_below(
        hub,
        &mac().ids(),
        &[],
        (action, &ide_thread::actor::Actor::of(ide_thread::actor::PHONE)),
        home,
    )
}

#[test]
fn the_iphone_makes_a_trusted_workspace_in_a_new_folder_below_home() {
    let scratch = ide_core::testing::Scratch::new("carry-create");
    let home = scratch.path().to_path_buf();
    let hub = listing_hub();
    let server = ide_companion::server_target(&mac().prefix);
    let create = Action::CreateWorkspace {
        server: server.clone(),
        folder: "app".into(),
        name: Some("App".into()),
        make_folder: true,
        trust: true,
    };
    assert_eq!(on_list(&hub, &home, &create), Some(Handled::Done));
    assert!(home.join("app").is_dir(), "the folder was made");
    let list = hub.tabs().list();
    assert_eq!(list.workspaces.len(), 1);
    assert_eq!(list.workspaces[0].name, "App");
    assert!(list.workspaces[0].trusted);
    let snapshot = crate::cloud::snapshot::snapshot(&hub, &[], &mac());
    let shown = mac().ids().workspace(&list.workspaces[0].folder);
    assert!(snapshot.workspaces.iter().any(|w| w.id == shown && w.trusted));

    for outside in ["../elsewhere", "/etc", "app/.git", ".config/x"] {
        let create = Action::CreateWorkspace {
            server: server.clone(),
            folder: outside.into(),
            name: None,
            make_folder: true,
            trust: false,
        };
        assert!(
            matches!(on_list(&hub, &home, &create), Some(Handled::Refused(_))),
            "{outside}"
        );
    }
    assert_eq!(hub.tabs().list().workspaces.len(), 1);
}

#[test]
fn the_iphone_lists_the_folders_below_home() {
    let scratch = ide_core::testing::Scratch::new("carry-browse");
    let home = scratch.path().to_path_buf();
    for folder in ["code/app", "Documents", ".hidden"] {
        std::fs::create_dir_all(home.join(folder)).unwrap();
    }
    let hub = listing_hub();
    let browse = |folder: Option<&str>| {
        on_list(
            &hub,
            &home,
            &Action::Fetch(Want::Folders {
                server: ide_companion::server_target(&mac().prefix),
                folder: folder.map(str::to_owned),
            }),
        )
    };
    let Some(Handled::Detail(Detail::Folders(top))) = browse(None) else {
        panic!("no folders");
    };
    assert_eq!(top.folders, ["code", "Documents"]);
    assert_eq!(top.parent, None);
    let Some(Handled::Detail(Detail::Folders(code))) = browse(Some("code")) else {
        panic!("no folders");
    };
    assert_eq!(code.folders, ["app"]);
    assert_eq!(code.parent.as_deref(), Some(top.folder.as_str()));
    assert!(matches!(browse(Some("/")), Some(Handled::Refused(_))));
}

#[test]
fn the_iphone_trusts_and_removes_a_workspace_by_the_id_it_shows() {
    let scratch = ide_core::testing::Scratch::new("carry-remove");
    let folder = std::fs::canonicalize(scratch.path()).unwrap();
    let hub = Hub::new("9.9.9", |_| {});
    hub.tabs().list_for_test(&folder, false);
    let shown = mac().ids().workspace(&folder);
    let trust = Action::TrustWorkspace {
        workspace: shown.clone(),
        trusted: true,
    };
    assert_eq!(on_list(&hub, &folder, &trust), Some(Handled::Done));
    assert!(hub.tabs().list().workspaces[0].trusted);

    hub.terminals()
        .open(ide_wire::TerminalSpec {
            program: ide_wire::TerminalProgram::Command {
                program: "/bin/sleep".into(),
                args: vec!["30".into()],
            },
            cwd: folder.clone(),
            columns: 80,
            rows: 24,
            env: Vec::new(),
            shell_integration: false,
            ssh_integration: false,
            scrollback: 0,
            name: Some("busy".into()),
        })
        .expect("a terminal");
    let remove = |stop| Action::RemoveWorkspace {
        workspace: shown.clone(),
        stop,
    };
    assert!(
        matches!(on_list(&hub, &folder, &remove(false)), Some(Handled::Detail(Detail::Busy(names))) if names.len() == 1),
        "what runs there is named first"
    );
    assert_eq!(hub.tabs().list().workspaces.len(), 1);
    assert_eq!(on_list(&hub, &folder, &remove(true)), Some(Handled::Done));
    assert!(hub.tabs().list().workspaces.is_empty());
    assert!(folder.exists(), "the files stay");
    assert!(matches!(
        on_list(&hub, &folder, &remove(true)),
        Some(Handled::Refused(_))
    ));
    assert_eq!(on_list(&hub, &folder, &Action::Stop { session: shown }), None);
}

#[test]
fn the_iphone_trusts_a_folder_that_is_on_no_list_and_only_has_work_running() {
    let scratch = ide_core::testing::Scratch::new("carry-trust-running");
    let folder = std::fs::canonicalize(scratch.path()).unwrap();
    let hub = listing_hub();
    let agents = [crate::cloud::snapshot::tests::agent(
        7,
        "claude",
        &folder.display().to_string(),
        None,
        "",
    )];
    let trust = |trusted| Action::TrustWorkspace {
        workspace: mac().ids().workspace(&folder),
        trusted,
    };
    let carried = |action| {
        let ids = mac().ids();
        crate::cloud::list::carry_out_below(
            &hub,
            &ids,
            &agents,
            (&action, &ide_thread::actor::Actor::of(ide_thread::actor::PHONE)),
            &folder,
        )
    };
    assert!(
        matches!(carried(trust(false)), Some(Handled::Refused(_))),
        "nothing to take back, so nothing joins the list"
    );
    assert!(hub.tabs().list().workspaces.is_empty());
    assert_eq!(carried(trust(true)), Some(Handled::Done));
    let listed = hub.tabs().list().workspaces;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].folder, folder);
    assert!(listed[0].trusted && listed[0].trusted_on_phone());
    let place = crate::cloud::open::place(&hub, &identity(Device::Linux), &agents, &mac().ids().workspace(&folder));
    assert!(place.is_ok_and(|place| place.runs()), "new work starts there now");
}

#[test]
fn a_server_without_workspaces_names_itself_and_what_it_can() {
    let hub = listing_hub();
    for device in [Device::Mac, Device::Linux] {
        let snapshot = crate::cloud::snapshot::snapshot(&hub, &[], &identity(device));
        assert!(snapshot.workspaces.is_empty());
        assert_eq!(snapshot.prefix, identity(device).prefix);
        assert_eq!(snapshot.prefix().as_deref(), Some(identity(device).prefix.as_str()));
        assert!(snapshot.can.iter().any(|can| can == ide_companion::CAN_CREATE));
    }
}

fn set_mode(session: &str, mode: &str) -> Action {
    Action::SetMode {
        session: session.into(),
        mode: mode.into(),
    }
}

fn mode_ids(view: &ide_companion::ThreadView) -> Vec<&str> {
    view.modes.iter().map(|mode| mode.id.as_str()).collect()
}

#[test]
fn a_session_no_client_shows_lists_and_switches_its_modes_without_plan_plus() {
    let dir = ide_core::testing::Scratch::new("carry-modes");
    let hub = Hub::new("9.9.9", |_| {});
    let id = start_claude(&hub, dir.path());
    let ids = mac().ids();
    let session = ids.agent(id);
    let agents = state::agents(&hub);
    let view = crate::bridge::thread_view(&hub, &ids, &agents[0]);
    assert_eq!(
        mode_ids(&view),
        ["default", "acceptEdits", "plan", "auto", "bypassPermissions"]
    );
    assert!(view.modes[0].checked, "a thread without a mode runs in the default");
    assert_eq!(
        carry(
            &hub,
            &mac(),
            &agents,
            &set_mode(&session, ide_session::modes::PLAN_PLUS)
        ),
        refused(t("Dafür muss Dango auf dem Mac geöffnet sein."))
    );
    assert_eq!(
        carry(&hub, &mac(), &agents, &set_mode(&session, "yolo")),
        refused(t("Der Agent bietet diese Wahl nicht mehr an."))
    );
    assert!(
        hub.tabs().kept().modes.is_empty(),
        "nothing switched, nothing remembered"
    );
    assert_eq!(
        carry(&hub, &mac(), &agents, &set_mode(&session, "auto")),
        super::unknown(),
        "the stand-in never confirms the switch, so it stays unclear (C9, F18)"
    );
    assert_eq!(
        super::super::modes::remembered(&hub, "claude"),
        None,
        "only a confirmed mode is remembered"
    );
    let close = Action::Close { session };
    assert_eq!(carry(&hub, &mac(), &agents, &close), Handled::Done);
    assert_eq!(carry(&hub, &mac(), &[], &set_mode(&ids.agent(id), "auto")), gone_text());
}

#[test]
fn a_shown_session_lists_its_clients_modes_and_hands_the_switch_to_it() {
    let dir = ide_core::testing::Scratch::new("carry-modes-shown");
    let hub = Hub::new("9.9.9", |_| {});
    let id = start_claude(&hub, dir.path());
    let ids = mac().ids();
    let agents = state::agents(&hub);
    let modes: Vec<ide_companion::ModeChoice> = (ide_session::modes::claude("planPlus", true).into_iter())
        .map(|mode| ide_companion::ModeChoice {
            id: mode.id,
            label: mode.label,
            symbol: mode.symbol.map(str::to_owned),
            section: mode.section,
            checked: mode.checked,
            enabled: mode.enabled,
        })
        .collect();
    let mut shown = tab("a-9", Kind::Agent, Backing::Client);
    shown.thread = Some(agents[0].thread.id().to_string());
    shown.modes = modes.clone();
    hub.tabs().report(1, report(vec![shown]));
    let view = crate::bridge::thread_view(&hub, &ids, &agents[0]);
    assert_eq!(view.modes, modes, "the tab's list, with Plan+");
    let switch = set_mode(&ids.agent(id), ide_session::modes::PLAN_PLUS);
    assert_eq!(
        carry(&hub, &mac(), &agents, &switch),
        Handled::Forward {
            connection: 1,
            action: set_mode("a-9", ide_session::modes::PLAN_PLUS)
        }
    );
    assert!(hub.tabs().kept().modes.is_empty(), "the client remembers its own");
    hub.tabs().client_gone(1);
    let close = Action::Close { session: ids.agent(id) };
    assert_eq!(carry(&hub, &mac(), &agents, &close), Handled::Done);
}

/// The stops a [`stopping_stand_in`] in `dir` heard, by what they are to stop, once as many as `count` came.
fn stops_heard(dir: &Path, count: usize) -> Vec<String> {
    let mut heard: Vec<String> = Vec::new();
    eventually(Duration::from_secs(30), "the agent hears the stops", || {
        let stops = std::fs::read_to_string(dir.join("stops")).unwrap_or_default();
        heard = stops.lines().map(str::to_owned).collect();
        heard.len() >= count
    });
    heard
}

/// A `claude` in `dir` that runs the background task `b1`, begins a turn with each prompt and notes the stops it hears.
fn stopping_stand_in(dir: &Path) -> ide_session::PortableLaunch {
    let launch = claude_stand_in(dir);
    let body = r#"#!/bin/sh
here=$(dirname "$0")
read -r init
cat "$here/init.json"
printf '%s\n' '{"type":"system","subtype":"task_started","task_id":"b1","task_type":"local_bash","description":"build","session_id":"s-1"}'
printf '%s\n' '{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b1","task_type":"local_bash","description":"build"}],"session_id":"s-1"}'
while IFS= read -r line; do
  case "$line" in
  *'"subtype":"interrupt"'*) echo turn >> "$here/stops" ;;
  *'"subtype":"stop_task"'*) echo task >> "$here/stops" ;;
  *'"type":"user"'*)
    id=${line##*'"uuid":"'}
    printf '{"type":"command_lifecycle","command_uuid":"%s","state":"started"}\n' "${id%%'"'*}" ;;
  esac
done
"#;
    std::fs::write(dir.join("claude"), body).expect("writes");
    launch
}

/// A hub that runs a [`stopping_stand_in`] in `dir`, its turn and its task running, with its id and since when both do.
fn stoppable(dir: &Path) -> (Arc<Hub>, u64, f64) {
    let hub = Hub::new("9.9.9", |_| {});
    let id = start_launch(&hub, &stopping_stand_in(dir));
    let sent = state::command(&hub, id, &Command::Send(Prompt::new("go")));
    assert!(matches!(sent, Some(SessionReply::Sent(Ok(_)))), "{sent:?}");
    eventually(Duration::from_secs(30), "a turn and a task run", || {
        let thread = state::agent(&hub, id).expect("runs").thread;
        thread.working_since().is_some() && !thread.background().is_empty()
    });
    (hub, id, crate::cloud::bridge::now_ms())
}

/// How the hub ended `action`, which the iPhone sent at `sent` under `id`.
fn sent_at(hub: &Hub, (id, sent): (&str, f64), action: Action) -> Outcome {
    let command = ide_companion::Command {
        id: id.into(),
        sent,
        action,
    };
    crate::bridge::carry_out_now(hub, &command, Actor::of(ide_thread::actor::PHONE)).outcome
}

/// Stops to session `id` go by what runs, though `hub` cannot tell which commands it took before.
fn stops_go_by_what_runs(hub: &Hub, dir: &Path, (id, now): (u64, f64)) {
    let session = hub.companion().identity().ids().agent(id);
    let stop = || Action::Stop {
        session: session.clone(),
    };
    let task = |task: &str| Action::StopTask {
        session: session.clone(),
        task: task.into(),
    };
    let before = now - CLOCKS_MS - 60_000.0;
    assert_eq!(sent_at(hub, ("old-turn", before), stop()), Outcome::Done);
    assert_eq!(sent_at(hub, ("old-task", before), task("b1")), Outcome::Done);
    assert_eq!(sent_at(hub, ("ended-task", now), task("b0")), Outcome::Done);
    // Sent by a clock behind the server's, but after the user saw both run.
    let behind = now - CLOCKS_MS + 60_000.0;
    assert_eq!(sent_at(hub, ("task", behind), task("b1")), Outcome::Done);
    assert_eq!(sent_at(hub, ("turn", behind), stop()), Outcome::Done);
    assert_eq!(
        sent_at(hub, ("turn", behind), stop()),
        Outcome::Done,
        "answered as it ended"
    );
    assert_eq!(sent_at(hub, ("task-2", now), task("b1")), Outcome::Done);
    assert_eq!(
        stops_heard(dir, 3),
        ["task", "turn", "task"],
        "neither the older ones nor a repeat"
    );
    let answer = Action::Answer {
        session: session.clone(),
        entry: 1,
        choice: "p0".into(),
        text: None,
        answers: Vec::new(),
        token: "x".into(),
    };
    assert_eq!(
        sent_at(hub, ("answer", before), answer),
        Outcome::Refused(t("Die Anfrage wartet nicht mehr.").into())
    );
}

#[test]
fn after_a_damaged_or_unreadable_journal_stops_go_by_what_runs() {
    let damaged = ide_core::testing::Scratch::new("carry-stop-damaged");
    let (hub, id, now) = stoppable(damaged.path());
    let file = damaged.path().join("commands.json");
    std::fs::write(&file, b"{not json").unwrap();
    hub.companion().once().keep_in(file, now);
    stops_go_by_what_runs(&hub, damaged.path(), (id, now));

    let unreadable = ide_core::testing::Scratch::new("carry-stop-unreadable");
    let (hub, id, now) = stoppable(unreadable.path());
    let file = unreadable.path().join("commands.json");
    std::fs::create_dir(&file).unwrap();
    hub.companion().once().keep_in(file, now);
    stops_go_by_what_runs(&hub, unreadable.path(), (id, now));
}

#[test]
fn after_a_restart_with_a_disk_that_takes_nothing_stops_go_by_what_runs() {
    use std::os::unix::fs::PermissionsExt;

    let scratch = ide_core::testing::Scratch::new("carry-stop-locked");
    let locked = scratch.path().join("locked");
    std::fs::create_dir(&locked).unwrap();
    let file = locked.join("commands.json");
    std::fs::write(&file, b"[]").unwrap();
    std::fs::set_permissions(&locked, PermissionsExt::from_mode(0o500)).unwrap();
    let (hub, id, now) = stoppable(scratch.path());
    hub.companion().once().keep_in(file, now);
    stops_go_by_what_runs(&hub, scratch.path(), (id, now));
    std::fs::set_permissions(&locked, PermissionsExt::from_mode(0o700)).unwrap();
}
