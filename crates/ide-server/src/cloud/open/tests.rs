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

use ide_companion::{Report, ReportedWorkspace};

use crate::cloud::snapshot::tests::{agent as session, claude_stand_in, identity, open_terminal};

fn mac() -> Identity {
    identity(Device::Mac)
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
fn nothing_starts_in_a_folder_the_user_does_not_trust() {
    let hub = hub_with("/w/new", None, false);
    let why = refused(t("Dem Ordner ist auf dem Mac noch nicht vertraut."));
    assert_eq!(
        agent(&hub, &mac(), &[], &workspace("/w/new"), "claude", Some("hi")),
        why
    );
    assert_eq!(terminal(&hub, &mac(), &[], &workspace("/w/new"), Some("ls")), why);
}

#[test]
fn a_workspace_the_server_does_not_have_is_refused() {
    let hub = Hub::new("9.9.9", |_| {});
    let why = refused(t("Der Arbeitsbereich ist auf dem Server nicht mehr offen."));
    assert_eq!(agent(&hub, &mac(), &[], &workspace("/w/none"), "claude", None), why);
    assert_eq!(terminal(&hub, &mac(), &[], &workspace("/w/none"), None), why);
}

#[test]
fn the_folder_of_running_work_takes_new_work_only_on_linux() {
    let hub = Hub::new("9.9.9", |_| {});
    let agents = vec![session(7, "codex", "/srv/api", None, "")];
    assert_eq!(
        agent(&hub, &mac(), &agents, &workspace("/srv/api"), "claude", None),
        refused(t("Dem Ordner ist auf dem Mac noch nicht vertraut."))
    );
    assert_eq!(
        agent(
            &hub,
            &identity(Device::Linux),
            &agents,
            &workspace("/srv/api"),
            "gemini",
            None
        ),
        refused(t("Dieser Agent ist auf dem Server nicht installiert."))
    );
    let dir = ide_core::testing::Scratch::new("open-terminal-folder");
    let id = open_terminal(&hub, dir.path(), "exec cat");
    let found = place(&hub, &identity(Device::Linux), &[], &mac().ids().workspace(dir.path())).expect("found");
    assert_eq!(found.folder, dir.path());
    assert!(found.runs && !found.trusted);
    hub.terminals().close(id);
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
    let mut missing = claude_stand_in(dir.path());
    missing.path = PortablePath::Claude {
        program: dir.path().join("nowhere"),
        remote_control: None,
        rewind: None,
    };
    assert_eq!(start(&hub, &missing), None);
    let session = start(&hub, &claude_stand_in(dir.path())).expect("the stand-in starts");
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
