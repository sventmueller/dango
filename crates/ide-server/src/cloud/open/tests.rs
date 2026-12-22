use super::*;

#[test]
fn a_new_claude_session_gets_a_version_4_uuid() {
    let id = new_uuid();
    let parts: Vec<&str> = id.split('-').collect();
    assert_eq!(parts.iter().map(|p| p.len()).collect::<Vec<_>>(), [8, 4, 4, 4, 12]);
    assert!(parts[2].starts_with('4'));
    assert_ne!(new_uuid(), id);
}

use std::path::Path;
use std::sync::Arc;

use ide_companion::{Device, Report, ReportedWorkspace};
use ide_thread::actor::{self, Actor};

use crate::cloud::snapshot::tests::{agent as session, claude_stand_in, identity, open_terminal};
use crate::origin::local;
use crate::tabs::workspace_list::{Remembered, Trust as _};

fn mac() -> Identity {
    identity(Device::Mac)
}

fn agent(
    hub: &Hub,
    identity: &Identity,
    agents: &[Agent],
    workspace: &str,
    agent: &str,
    prompt: Option<&str>,
) -> Handled {
    let new = NewThread {
        workspace,
        agent,
        prompt,
        attachments: Vec::new(),
        by: &By {
            key: None,
            actor: Actor::of(actor::PHONE),
            sent: None,
        },
    };
    agent_with(hub, identity, agents, new)
}

fn terminal(hub: &Hub, identity: &Identity, agents: &[Agent], workspace: &str, command: Option<&str>) -> Handled {
    let by = By {
        key: None,
        actor: Actor::of(actor::PHONE),
        sent: None,
    };
    super::terminal(hub, identity, agents, workspace, (command, &by))
}

/// A hub whose client reported the workspace of `folder`.
fn hub_with(folder: &str, remote: Option<&str>, trusted: bool) -> Arc<Hub> {
    let hub = Hub::new("9.9.9", |_| {});
    hub.tabs().report(
        1,
        Report {
            workspaces: vec![ReportedWorkspace {
                client: "local-1".into(),
                folder: folder.into(),
                name: "w".into(),
                path: folder.into(),
                remote: remote.map(str::to_owned),
                trusted,
                ..ReportedWorkspace::default()
            }],
            companion: true,
            accounts: None,
        },
    );
    hub
}

fn workspace(folder: &str) -> String {
    mac().ids().workspace(Path::new(folder))
}

#[test]
fn a_remote_workspace_starts_nothing_without_the_mac() {
    let hub = hub_with("/w/far", Some("box"), true);
    let why = refused(t(
        "Ein entfernter Arbeitsbereich startet das nur, wenn Dango auf dem Mac geöffnet ist.",
    ));
    assert_eq!(agent(&hub, &mac(), &[], &workspace("/w/far"), "claude", None), why);
    assert_eq!(terminal(&hub, &mac(), &[], &workspace("/w/far"), None), why);
}

#[test]
fn nothing_starts_in_a_folder_the_user_does_not_trust_on_any_system() {
    let hub = hub_with("/w/new", None, false);
    let why = refused(not_trusted());
    let at = workspace("/w/new");
    for device in [Device::Mac, Device::Linux] {
        let identity = identity(device);
        assert_eq!(agent(&hub, &identity, &[], &at, "claude", Some("hi")), why);
        assert_eq!(terminal(&hub, &identity, &[], &at, Some("ls")), why);
    }
    assert!(hub.terminals().list().is_empty() && state::agents(&hub).is_empty());
}

#[test]
fn a_workspace_the_server_does_not_have_is_refused() {
    let hub = Hub::new("9.9.9", |_| {});
    let why = refused(t("Der Arbeitsbereich ist auf dem Server nicht mehr offen."));
    assert_eq!(agent(&hub, &mac(), &[], &workspace("/w/none"), "claude", None), why);
    assert_eq!(terminal(&hub, &mac(), &[], &workspace("/w/none"), None), why);
}

#[test]
fn the_folder_of_running_work_takes_new_work_once_it_is_trusted() {
    let dir = ide_core::testing::Scratch::new("open-terminal-folder");
    let folder = std::fs::canonicalize(dir.path()).expect("resolved");
    let hub = Hub::new("9.9.9", |_| {});
    let trust = Arc::new(Remembered::default());
    hub.tabs().use_trust(trust.clone());
    open_terminal(&hub, &folder, "exec cat");
    let at = workspace(&folder.display().to_string());
    for device in [Device::Mac, Device::Linux] {
        let found = place(&hub, &identity(device), &[], &at).expect("found");
        assert_eq!(found.folder, folder);
        assert!(!found.runs() && !found.trusted, "{device:?}");
        assert_eq!(
            terminal(&hub, &identity(device), &[], &at, None),
            refused(not_trusted())
        );
    }
    let agents = vec![session(7, "codex", "/srv/api", None, "")];
    assert_eq!(
        agent(
            &hub,
            &identity(Device::Linux),
            &agents,
            &workspace("/srv/api"),
            "claude",
            None
        ),
        refused(not_trusted()),
        "nor where only an agent runs"
    );
    assert_eq!(hub.terminals().list().len(), 1, "what runs there goes on");

    trust.trust(&folder).expect("trusted");
    for repeat in ["first", "a tab beside the list now keeps the folder"] {
        let found = place(&hub, &identity(Device::Linux), &[], &at).expect("found");
        assert!(found.runs() && found.trusted, "{repeat}");
        assert!(matches!(
            terminal(&hub, &identity(Device::Linux), &[], &at, None),
            Handled::Detail(_)
        ));
    }
    trust.revoke(&folder).expect("revoked");
    assert!(!place(&hub, &mac(), &[], &at).expect("found").runs());
    for terminal in hub.terminals().list() {
        hub.terminals().close(terminal.id);
    }
}

#[test]
fn a_folder_the_client_lets_run_untrusted_starts_work_without_trust() {
    let hub = hub_with("/w/loose", None, false);
    let mut kept = workspace_of(&hub, &mac().ids(), &workspace("/w/loose")).expect("kept");
    assert!(!place_of(&kept).expect("a place").runs());
    kept.runs_untrusted = true;
    let place = place_of(&kept).expect("a place");
    assert!(place.runs() && !place.trusted, "it runs, its hooks and settings do not");
}

#[test]
fn a_reported_workspace_runs_what_its_trust_allows() {
    let hub = hub_with("/w/app", None, true);
    let found = place(&hub, &mac(), &[], &workspace("/w/app")).expect("found");
    assert_eq!(found.folder, Path::new("/w/app"));
    assert!(found.runs && found.trusted);
}

#[test]
fn the_server_launches_claude_codex_and_opencode_in_the_folder() {
    let place = Place {
        folder: "/w/app".into(),
        trusted: true,
        runs: true,
    };
    let hub = Hub::new("9.9.9", |_| {});
    let claude = launch(&hub, "claude", &place).expect("claude");
    assert!(matches!(claude.path, PortablePath::Claude { .. }));
    assert_eq!(claude.session_id.as_deref().map(str::len), Some(36));
    assert_eq!(claude.folder, Path::new("/w/app"));
    assert!(claude.trusted);
    assert_eq!(claude.there, Some(("/w/app".into(), "/w/app".into())));
    let codex = launch(&hub, "codex", &place).expect("codex");
    assert!(matches!(codex.path, PortablePath::Codex { shared: false, .. }));
    assert!(
        launch(&hub, "codex-acp", &place).is_some(),
        "the id the Mac offers Codex by"
    );
    assert_eq!(codex.session_id, None);
    assert_eq!((codex.model, codex.effort), (None, None), "set as options once it runs");
    let opencode = launch(&hub, "opencode", &place).expect("opencode");
    assert!(matches!(opencode.path, PortablePath::OpenCode { .. }));
    assert!(
        launch(&hub, "gemini", &place).is_none(),
        "an agent new tabs do not offer"
    );
}

#[test]
fn a_launch_starts_on_the_agents_thread_or_says_it_did_not() {
    let dir = ide_core::testing::Scratch::new("open-start");
    let hub = Hub::new("9.9.9", |_| {});
    hub.tabs().list_for_test(dir.path(), true);
    let mut missing = claude_stand_in(dir.path());
    missing.path = PortablePath::Claude {
        program: dir.path().join("nowhere"),
        remote_control: None,
        rewind: None,
    };
    assert!(matches!(start(&hub, &missing), Launched::NotStarted(_)));
    let Launched::Started(session) = start(&hub, &claude_stand_in(dir.path())) else {
        panic!("the stand-in starts");
    };
    assert_eq!(state::agents(&hub).iter().map(|a| a.id).collect::<Vec<_>>(), [session]);
    let (tell, heard) = mpsc::channel();
    hub.agents().end(
        session,
        Box::new(move |reply| {
            let _ = tell.send(reply);
        }),
    );
    assert_eq!(heard.recv_timeout(START).ok(), Some(Reply::Done));
}

#[test]
fn the_iphones_mode_without_a_client_wins_over_the_apps_and_the_rest_stays() {
    let picked = AgentChoice {
        model: Some("opus".into()),
        effort: Some("high".into()),
        mode: Some("plan".into()),
        remote: None,
    };
    let kept = with_mode(picked.clone(), None);
    assert_eq!(kept, picked);
    let switched = with_mode(picked, Some("auto".into()));
    assert_eq!(switched.mode.as_deref(), Some("auto"));
    assert_eq!(switched.model.as_deref(), Some("opus"));
    assert_eq!(
        with_mode(AgentChoice::default(), None),
        AgentChoice::default(),
        "Linux: the agent's defaults"
    );
}

#[test]
fn a_start_whose_answer_comes_late_is_unclear_and_its_session_ended() {
    let dir = ide_core::testing::Scratch::new("open-start-late");
    let hub = Hub::new("9.9.9", |_| {});
    hub.tabs().list_for_test(dir.path(), true);
    let held = hub.agents().hold();
    let (launched, late) = start_within(&hub, &claude_stand_in(dir.path()), Duration::from_millis(1));
    assert_eq!(launched, Launched::Unclear, "no answer in time is no refusal (C14)");
    drop(held);
    late.expect("a thread waits for the late answer")
        .join()
        .expect("joined");
    assert!(
        state::agents(&hub).is_empty(),
        "what started after the caller gave up was ended"
    );
}

#[test]
fn a_new_thread_or_terminal_repeated_under_its_command_opens_one_tab() {
    let dir = ide_core::testing::Scratch::new("open-keyed");
    let hub = Hub::new("9.9.9", |_| {});
    let linux = identity(Device::Linux);
    let workspace_id = hub.tabs().list_for_test(dir.path(), true);
    let shown = linux.ids().workspace(dir.path());
    let by = By {
        key: Some("c-1"),
        actor: Actor::of(actor::PHONE),
        sent: None,
    };
    let open = || super::terminal(&hub, &linux, &[], &shown, (None, &by));
    assert!(matches!(open(), Handled::Detail(_)));
    assert!(matches!(open(), Handled::Detail(_)), "the repeat finds the tab");
    let lists = hub.tabs().tab_lists(Some(&workspace_id)).expect("listed");
    assert_eq!(lists[0].tabs.len(), 1, "one tab for one command (C8)");
    assert_eq!(lists[0].tabs[0].once.as_deref(), Some("c-1"));
    let tab = opened_by(&hub, "c-1").expect("found by the command");
    assert_eq!(tab, lists[0].tabs[0].id);
    crate::tabs::serve::close(&hub, &tab, &local());
    assert_eq!(
        open(),
        Handled::Refused(t("Die Sitzung gibt es auf dem Server nicht mehr.").to_owned()),
        "a closed tab does not come back with a late repeat"
    );
}
