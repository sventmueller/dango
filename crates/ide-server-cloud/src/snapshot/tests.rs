use std::sync::Arc;

use ide_companion::Device;
use ide_server_tabs::workspace_list::{Remembered, Trust as _};
use ide_server_terminals::testing::open_terminal;
use ide_thread::Update;

use super::*;
use crate::names::workspace_of;
use crate::testing::{Server, agent, identity, report, tab};

fn ids() -> Ids {
    identity(Device::Mac).ids()
}

/// A hub whose client shows `/w/app` with a terminal, an agent and a client tab, and a pending session in `/w/other`.
fn shown_hub() -> Arc<Server> {
    let hub = Server::new();
    hub.tabs().report(
        1,
        report(vec![
            tab("t-1", Kind::Terminal, Backing::Terminal(999)),
            tab("a-1", Kind::Agent, Backing::Agent("conv-1".into())),
            tab("c-1", Kind::Order, Backing::Client),
        ]),
    );
    hub.tabs().opened(
        Path::new("/w/other"),
        Tab::new(
            Kind::Agent,
            "Codex",
            Backing::Agent(String::new()),
            Some("codex".into()),
            Some(6),
        ),
    );
    hub
}

fn running_agents() -> Vec<Agent> {
    let mut working = agent(5, "claude", "/w/app", Some("conv-1"), "Fix");
    working.thread.apply(Update::Status(ide_thread::Status::Running));
    vec![
        working,
        agent(6, "codex", "/w/other", Some("conv-6"), ""),
        agent(8, "claude", "/w/app", None, "Side"),
        agent(7, "opencode", "/w/orphan", None, "Lost"),
    ]
}

#[test]
fn the_snapshot_lays_the_servers_sessions_over_the_reported_tabs() {
    let hub = shown_hub();
    let agents = running_agents();
    let ids = ids();
    let shown = snapshot(&hub, &agents, &identity(Device::Mac));
    assert_eq!(shown.mac, "Studio");
    assert_eq!(shown.app, ide_product::NAME);
    assert!(shown.sealed);
    assert_eq!(shown.device, Device::Mac);
    let workspaces: Vec<&str> = shown.workspaces.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(workspaces, ["app", "other", "orphan"]);
    let sessions: Vec<String> = shown.sessions.iter().map(|s| s.id.clone()).collect();
    assert_eq!(
        sessions,
        [
            ids.client("t-1"),
            ids.agent(5),
            ids.client("c-1"),
            ids.agent(6),
            ids.agent(8),
            ids.agent(7)
        ]
    );
    let terminal = &shown.sessions[0];
    assert_eq!(
        (
            terminal.title.as_str(),
            terminal.detail.as_str(),
            terminal.status,
            terminal.finished
        ),
        ("tab t-1", "detail t-1", Status::Waiting, 3)
    );
    let working = &shown.sessions[1];
    assert_eq!(working.title, "Fix");
    assert_eq!(working.status, Status::Running);
    assert_eq!(working.agent.as_deref(), Some("claude"));
    let pending = &shown.sessions[3];
    assert_eq!(pending.title, "Codex", "an untitled thread keeps the tab's title");
    assert_eq!(pending.workspace, ids.workspace(Path::new("/w/other")));
    let side = &shown.sessions[4];
    assert_eq!((side.kind, side.title.as_str()), (Kind::Agent, "Side"));
    assert_eq!(side.workspace, ids.workspace(Path::new("/w/app")));
    assert_eq!(shown.workspaces[0].agents[0].id, "gemini", "the client's agents");
    assert!(
        shown.workspaces[1].agents.is_empty(),
        "nothing starts in an untrusted folder"
    );
    let orphan = &shown.workspaces[2];
    assert_eq!(
        (orphan.trusted, orphan.runs_untrusted, orphan.remote.as_deref()),
        (false, false, None)
    );
}

#[test]
fn a_folder_nobody_reported_is_locked_until_it_is_trusted_on_any_system() {
    let hub = Server::new();
    let trust = Arc::new(Remembered::default());
    hub.tabs().use_trust(trust.clone());
    let agents = vec![agent(7, "codex", "/srv/api", None, "")];
    for device in [Device::Mac, Device::Linux] {
        let shown = snapshot(&hub, &agents, &identity(device));
        let workspace = &shown.workspaces[0];
        assert_eq!(workspace.name, "api");
        assert_eq!(workspace.remote, None, "the folder is on the server's own machine");
        assert!(!workspace.runs(), "{device:?}");
        assert!(workspace.agents.is_empty(), "nothing to start there");
        assert_eq!(
            shown.sessions[0].agent.as_deref(),
            Some("codex"),
            "what runs there shows"
        );
    }
    trust.trust(Path::new("/srv/api")).expect("trusted");
    let workspace = &snapshot(&hub, &agents, &identity(Device::Linux)).workspaces[0];
    assert!(workspace.trusted && !workspace.runs_untrusted);
    assert_eq!(
        workspace.agents,
        crate::catalogue::offers(hub.agents(), hub.companion().agents()),
        "what is installed here"
    );
}

#[test]
fn a_listed_folder_without_trust_is_locked_on_any_system() {
    let hub = Server::new();
    hub.tabs().list_for_test(Path::new("/w/app"), false);
    for device in [Device::Mac, Device::Linux] {
        let shown = snapshot(&hub, &[], &identity(device));
        assert!(!shown.workspaces[0].runs(), "{device:?}");
        assert!(shown.workspaces[0].agents.is_empty());
    }
}

#[test]
fn a_trusted_workspace_without_a_client_offers_the_servers_agents() {
    let mut workspace = Workspace {
        folder: "/w/app".into(),
        name: "app".into(),
        trusted: true,
        ..Workspace::default()
    };
    let identity = identity(Device::Mac);
    let hub = Server::new();
    assert_eq!(
        shown_workspace(&hub, &workspace, "w", &identity).agents.len(),
        crate::catalogue::offers(hub.agents(), hub.companion().agents()).len()
    );
    workspace.remote = Some("box".into());
    assert!(
        shown_workspace(&hub, &workspace, "w", &identity).agents.is_empty(),
        "a remote one runs there"
    );
    workspace.remote = None;
    workspace.trusted = false;
    workspace.runs_untrusted = true;
    let shown = shown_workspace(&hub, &workspace, "w", &identity);
    assert_eq!(
        shown.agents.len(),
        crate::catalogue::offers(hub.agents(), hub.companion().agents()).len()
    );
    assert!(!shown.orders && shown.git.is_none() && shown.ci.is_none());
}

#[test]
fn a_target_is_found_with_the_client_that_has_it_open() {
    let hub = shown_hub();
    let agents = running_agents();
    let ids = ids();
    let target = |target: &str| client_target(&hub, &agents, &ids, target);
    assert_eq!(
        target(&ids.workspace(Path::new("/w/app"))),
        Some((1, "local-app".into()))
    );
    assert_eq!(target(&ids.terminal(999)), Some((1, "t-1".into())));
    assert_eq!(target(&ids.agent(5)), Some((1, "a-1".into())));
    assert_eq!(target(&ids.client("c-1")), Some((1, "c-1".into())));
    assert_eq!(target(&ids.agent(6)), None, "no client has /w/other open");
    assert_eq!(target(&ids.workspace(Path::new("/w/other"))), None);
    assert_eq!(target(&ids.agent(8)), None);
}

#[test]
fn a_clients_tab_is_named_as_the_iphone_knows_it() {
    let hub = shown_hub();
    let agents = running_agents();
    let ids = ids();
    assert_eq!(shown_id(&hub, &agents, &ids, "t-1"), Some(ids.terminal(999)));
    assert_eq!(shown_id(&hub, &agents, &ids, "a-1"), Some(ids.agent(5)));
    assert_eq!(
        shown_id(&hub, &[], &ids, "a-1"),
        Some(ids.agent(5)),
        "the id it was first shown by, though its session ended"
    );
    assert_eq!(shown_id(&shown_hub(), &[], &ids, "a-1"), Some(ids.client("a-1")));
    assert_eq!(shown_id(&hub, &agents, &ids, "c-1"), Some(ids.client("c-1")));
    assert_eq!(shown_id(&hub, &agents, &ids, "x-1"), None);
}

#[test]
fn a_workspace_is_found_by_its_id() {
    let hub = shown_hub();
    let ids = ids();
    let found = workspace_of(&hub, &ids, &ids.workspace(Path::new("/w/other"))).expect("kept");
    assert_eq!(found.folder, Path::new("/w/other"));
    assert!(found.live.is_none());
    assert!(workspace_of(&hub, &ids, "abc.def.0-wnothing").is_none());
}

#[test]
fn pending_sessions_learn_the_agents_id_and_ended_ones_go() {
    let hub = shown_hub();
    let agents = running_agents();
    name_conversations(&hub, &agents);
    let kept = hub.tabs().kept();
    let other = kept.workspaces.iter().find(|w| w.name == "other").expect("kept");
    assert_eq!(other.tabs[0].backing, Backing::Agent("conv-6".into()));

    prune(&hub, &[]);
    assert_eq!(
        hub.tabs().kept().workspaces.len(),
        2,
        "no sessions at all may be a late answer"
    );
    prune(&hub, &agents[..1]);
    let kept = hub.tabs().kept();
    assert_eq!(kept.workspaces.len(), 1, "the session of /w/other ended");
    assert_eq!(kept.workspaces[0].tabs.len(), 3, "a client's tabs stay");
}

#[test]
fn a_terminal_is_titled_by_its_title_name_or_folder() {
    let mut info = TerminalInfo {
        id: 1,
        cwd: "/w/app".into(),
        title: String::new(),
        front: ide_wire::TerminalFront::Unknown,
        password: false,
        running: true,
        name: None,
        pid: 0,
    };
    assert_eq!(terminal_title(&info), "app");
    info.name = Some("build".into());
    assert_eq!(terminal_title(&info), "build");
    info.title = "vim".into();
    assert_eq!(terminal_title(&info), "vim");
}

#[test]
fn the_servers_terminals_show_in_their_tab_or_in_the_workspace_of_their_folder() {
    let dir = ide_core::testing::Scratch::new("snapshot-terminals");
    let hub = Server::new();
    let tabbed = open_terminal(hub.terminals(), dir.path(), "exec cat");
    let loose = open_terminal(hub.terminals(), dir.path(), "exec cat");
    hub.tabs().opened(
        Path::new("/w/app"),
        Tab::new(Kind::Terminal, "zsh", Backing::Terminal(tabbed), None, None),
    );
    let ids = ids();
    let shown = snapshot(&hub, &[], &identity(Device::Mac));
    let sessions: Vec<(&str, Kind)> = shown.sessions.iter().map(|s| (s.id.as_str(), s.kind)).collect();
    assert_eq!(
        sessions,
        [
            (ids.terminal(tabbed).as_str(), Kind::Terminal),
            (ids.terminal(loose).as_str(), Kind::Terminal)
        ]
    );
    assert_eq!(
        shown.sessions[0].title, "probe",
        "without a client the terminal names itself"
    );
    assert_eq!(shown.sessions[1].workspace, ids.workspace(dir.path()));
    assert_eq!(shown.workspaces.len(), 2);
    prune(&hub, &[]);
    assert_eq!(
        hub.tabs().kept().workspaces[0].tabs.len(),
        1,
        "a running terminal keeps its tab"
    );
    hub.terminals().close(tabbed);
    hub.terminals().close(loose);
}

#[test]
fn a_remote_workspace_carries_the_id_its_own_server_shows_it_by() {
    let hub = Server::new();
    let mut reported = report(Vec::new());
    reported.workspaces[0].remote = Some("evo-1".into());
    reported.workspaces[0].served = Some("box.0-w12".into());
    hub.tabs().report(1, reported);
    let shown = snapshot(&hub, &[], &identity(Device::Mac));
    assert_eq!(shown.workspaces[0].served.as_deref(), Some("box.0-w12"));
    hub.tabs().client_gone(1);
    let shown = snapshot(&hub, &[], &identity(Device::Mac));
    assert!(
        shown.workspaces.iter().all(|w| w.served.is_none()),
        "only a client knows it"
    );
}

#[test]
fn a_new_tab_is_one_row_with_its_session_before_the_agent_named_it() {
    let hub = Server::new();
    let starting = agent(9, "claude", "/w/app", None, "New");
    let mut opened = tab("a-9", Kind::Agent, Backing::Client);
    opened.thread = Some(starting.thread.id().to_string());
    hub.tabs().report(1, report(vec![opened]));
    let agents = vec![starting];
    let ids = ids();
    let shown = snapshot(&hub, &agents, &identity(Device::Mac));
    let sessions: Vec<String> = shown.sessions.iter().map(|s| s.id.clone()).collect();
    assert_eq!(sessions, [ids.agent(9)], "not the tab and the session apart");
    assert_eq!(
        client_target(&hub, &agents, &ids, &ids.agent(9)),
        Some((1, "a-9".into()))
    );
    assert_eq!(shown_id(&hub, &agents, &ids, "a-9"), Some(ids.agent(9)));
}

#[test]
fn a_thread_keeps_the_id_it_was_first_shown_by_once_its_session_runs() {
    let hub = Server::new();
    let starting = agent(9, "claude", "/w/app", None, "New");
    let mut opened = tab("a-9", Kind::Agent, Backing::Client);
    opened.thread = Some(starting.thread.id().to_string());
    hub.tabs().report(1, report(vec![opened]));
    let ids = ids();
    let first = ids.client("a-9");
    let before = snapshot(&hub, &[], &identity(Device::Mac));
    assert_eq!(before.sessions[0].id, first);
    let agents = vec![starting];
    let after = snapshot(&hub, &agents, &identity(Device::Mac));
    let sessions: Vec<&str> = after.sessions.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(sessions, [first.as_str()], "the iPhone's screen of it stays bound");
    assert_eq!(after.sessions[0].title, "New", "with what the session says");
    assert_eq!(names::resolve(&hub, &ids, &agents, &first), ids.agent(9));
    assert_eq!(shown_id(&hub, &agents, &ids, "a-9"), Some(first.clone()));
    assert_eq!(names::resolve(&hub, &ids, &agents, &ids.agent(9)), ids.agent(9));
    assert_eq!(names::resolve(&hub, &ids, &agents, "other-a1"), "other-a1");
}

#[test]
fn both_ids_of_a_thread_carry_its_thread_id() {
    let hub = Server::new();
    let starting = agent(9, "claude", "/w/app", None, "New");
    let thread = starting.thread.id().to_string();
    let mut opened = tab("a-9", Kind::Agent, Backing::Client);
    opened.thread = Some(thread.clone());
    hub.tabs()
        .report(2, report(vec![opened, tab("t-1", Kind::Terminal, Backing::Client)]));
    let before = snapshot(&hub, &[], &identity(Device::Mac));
    assert_eq!(before.sessions[0].thread.as_deref(), Some(thread.as_str()));
    assert_eq!(before.sessions[1].thread, None, "a terminal has none");
    let after = snapshot(&hub, &[starting], &identity(Device::Mac));
    assert_eq!(after.sessions[0].thread.as_deref(), Some(thread.as_str()));
}

#[test]
fn a_clients_tab_names_the_command_that_opened_it() {
    let hub = Server::new();
    let starting = agent(9, "claude", "/w/app", None, "New");
    let mut opened = tab("a-9", Kind::Agent, Backing::Client);
    opened.thread = Some(starting.thread.id().to_string());
    opened.command = Some("c-1".into());
    hub.tabs()
        .report(1, report(vec![opened, tab("t-1", Kind::Terminal, Backing::Client)]));
    let before = snapshot(&hub, &[], &identity(Device::Mac));
    assert_eq!(before.sessions[0].command.as_deref(), Some("c-1"));
    assert_eq!(before.sessions[1].command, None);
    let after = snapshot(&hub, &[starting], &identity(Device::Mac));
    assert_eq!(
        after.sessions[0].command.as_deref(),
        Some("c-1"),
        "once the server runs it too"
    );
}

#[test]
fn a_kept_tab_goes_by_its_own_id_while_it_runs_and_over_a_restart() {
    let dir = ide_core::testing::Scratch::new("snapshot-kept-id");
    let file = dir.path().join("server-state.json");
    let ids = ids();
    let mac = identity(Device::Mac);
    let before = Server::new();
    before.tabs().keep_in(file.clone());
    before.tabs().list_for_test(Path::new("/w/app"), true);
    let tab = ide_server_tabs::Tab::kept_new(Kind::Agent, "Claude", Some("claude".into()), None);
    let id = tab.id.clone();
    before.tabs().insert(Path::new("/w/app"), tab, None).expect("kept");
    before.tabs().started(
        &id,
        Backing::Agent("conv".into()),
        Some(9),
        None,
        &ide_server_agents::testing::local(),
    );
    let running = vec![agent(9, "claude", "/w/app", Some("conv"), "Claude")];
    let shown = snapshot(&before, &running, &mac);
    assert_eq!(shown.sessions[0].id, ids.tab(&id), "not the session's number (F7)");
    let thread = crate::threads::thread_view(&before, &ids, &running[0]);
    assert_eq!(thread.session, ids.tab(&id), "its thread record goes by the same id");
    assert_eq!(names::resolve(&before, &ids, &running, &ids.tab(&id)), ids.agent(9));
    drop(before);

    let after = Server::new();
    after.tabs().keep_in(file);
    let stopped = snapshot(&after, &[], &mac);
    assert_eq!(stopped.sessions[0].id, ids.tab(&id), "the same id after the restart");
    after.tabs().started(
        &id,
        Backing::Agent("conv".into()),
        Some(12),
        None,
        &ide_server_agents::testing::local(),
    );
    let resumed = vec![agent(12, "claude", "/w/app", Some("conv"), "Claude")];
    assert_eq!(snapshot(&after, &resumed, &mac).sessions[0].id, ids.tab(&id));
    assert_eq!(
        names::resolve(&after, &ids, &resumed, &ids.tab(&id)),
        ids.agent(12),
        "a prompt the iPhone kept under the old id reaches the tab's new session"
    );
}

#[test]
fn a_terminal_names_the_agent_in_front_of_it() {
    let named = |front| {
        agent_in_front(&TerminalInfo {
            id: 1,
            cwd: "/w/app".into(),
            title: "zsh".into(),
            front,
            password: false,
            running: true,
            name: None,
            pid: 1,
        })
    };
    assert_eq!(
        named(ide_wire::TerminalFront::Agent("claude".into())).as_deref(),
        Some("claude")
    );
    assert_eq!(named(ide_wire::TerminalFront::Shell("zsh".into())), None);
}
