use super::*;

use std::path::Path;
use std::sync::Arc;

use ide_companion::{Device, Report, ReportedWorkspace};
use ide_thread::actor::{self, Actor};

use crate::testing::{Server, identity};

fn mac() -> Identity {
    identity(Device::Mac)
}

fn agent(
    hub: &Arc<Server>,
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
            spoken: false,
        },
    };
    agent_with(hub, identity, agents, new)
}

fn terminal(
    hub: &Arc<Server>,
    identity: &Identity,
    agents: &[Agent],
    workspace: &str,
    command: Option<&str>,
) -> Handled {
    let by = By {
        key: None,
        actor: Actor::of(actor::PHONE),
        sent: None,
        spoken: false,
    };
    super::terminal(hub, identity, agents, workspace, (command, &by))
}

/// A hub whose client reported the workspace of `folder`.
fn hub_with(folder: &str, remote: Option<&str>, trusted: bool) -> Arc<Server> {
    let hub = Server::new();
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
    assert!(hub.terminals().list().is_empty() && sessions::agents(hub.agents()).is_empty());
}

#[test]
fn a_workspace_the_server_does_not_have_is_refused() {
    let hub = Server::new();
    let why = refused(t("Der Arbeitsbereich ist auf dem Server nicht mehr offen."));
    assert_eq!(agent(&hub, &mac(), &[], &workspace("/w/none"), "claude", None), why);
    assert_eq!(terminal(&hub, &mac(), &[], &workspace("/w/none"), None), why);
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
    assert!(found.runs() && found.trusted);
}
