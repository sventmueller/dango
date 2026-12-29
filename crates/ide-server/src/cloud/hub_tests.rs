//! The iPhone's commands that open tabs and change the list of workspaces, against the whole server.

use std::path::Path;
use std::sync::Arc;

use ide_companion::{Action, Detail, Device};
use ide_server_agents::testing::local;
use ide_server_cloud::commands::{By, Handled, refused};
use ide_server_cloud::companion::Identity;
use ide_server_cloud::list::carry_out_below;
use ide_server_cloud::open::{NewThread, agent_with, place, terminal};
use ide_server_cloud::snapshot::snapshot;
use ide_server_cloud::testing::{agent, identity};
use ide_server_terminals::testing::open_terminal;
use ide_thread::actor::{self, Actor};
use splat_i18n::t;

use crate::Hub;
use crate::tabs::place::not_trusted;
use crate::tabs::workspace_list::{Remembered, Trust as _};

fn mac() -> Identity {
    identity(Device::Mac)
}

/// A hub whose list answers trust questions from memory.
fn listing_hub() -> Arc<Hub> {
    let hub = Hub::new("9.9.9", |_| {});
    hub.tabs().use_trust(Arc::new(Remembered::default()));
    hub
}

fn on_list(hub: &Hub, home: &Path, action: &Action) -> Option<Handled> {
    carry_out_below(hub, &mac().ids(), &[], (action, &Actor::of(actor::PHONE)), home)
}

/// A command of the iPhone without an id.
fn phone() -> By<'static> {
    By {
        key: None,
        actor: Actor::of(actor::PHONE),
        sent: None,
        spoken: false,
    }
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
    let snapshot = snapshot(&hub, &[], &mac());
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
        .open(
            ide_wire::TerminalSpec {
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
            },
            &ide_thread::actor::Actor::of(ide_thread::actor::LOCAL),
        )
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
    let agents = [agent(7, "claude", &folder.display().to_string(), None, "")];
    let trust = |trusted| Action::TrustWorkspace {
        workspace: mac().ids().workspace(&folder),
        trusted,
    };
    let carried = |action| {
        let ids = mac().ids();
        carry_out_below(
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
    let place = place(&hub, &identity(Device::Linux), &agents, &mac().ids().workspace(&folder));
    assert!(place.is_ok_and(|place| place.runs()), "new work starts there now");
}

#[test]
fn the_folder_of_running_work_takes_new_work_once_it_is_trusted() {
    let dir = ide_core::testing::Scratch::new("open-terminal-folder");
    let folder = std::fs::canonicalize(dir.path()).expect("resolved");
    let hub = Hub::new("9.9.9", |_| {});
    let trust = Arc::new(Remembered::default());
    hub.tabs().use_trust(trust.clone());
    open_terminal(hub.terminals(), &folder, "exec cat");
    let at = mac().ids().workspace(&folder);
    for device in [Device::Mac, Device::Linux] {
        let found = place(&hub, &identity(device), &[], &at).expect("found");
        assert_eq!(found.folder, folder);
        assert!(!found.runs() && !found.trusted, "{device:?}");
        assert_eq!(
            terminal(&hub, &identity(device), &[], &at, (None, &phone())),
            refused(not_trusted())
        );
    }
    let agents = vec![agent(7, "codex", "/srv/api", None, "")];
    assert_eq!(
        agent_with(
            &hub,
            &identity(Device::Linux),
            &agents,
            NewThread {
                workspace: &mac().ids().workspace(Path::new("/srv/api")),
                agent: "claude",
                prompt: None,
                attachments: Vec::new(),
                by: &phone(),
            }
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
            terminal(&hub, &identity(Device::Linux), &[], &at, (None, &phone())),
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
        spoken: false,
    };
    let open = || terminal(&hub, &linux, &[], &shown, (None, &by));
    assert!(matches!(open(), Handled::Detail(_)));
    assert!(matches!(open(), Handled::Detail(_)), "the repeat finds the tab");
    let lists = hub.tabs().tab_lists(Some(&workspace_id)).expect("listed");
    assert_eq!(lists[0].tabs.len(), 1, "one tab for one command (C8)");
    assert_eq!(lists[0].tabs[0].once.as_deref(), Some("c-1"));
    let tab = hub.tabs().by_key("c-1").expect("found by the command");
    assert_eq!(tab, lists[0].tabs[0].id);
    crate::tab_calls::close(hub.work(), &tab, &local());
    assert_eq!(
        open(),
        Handled::Refused(t("Die Sitzung gibt es auf dem Server nicht mehr.").to_owned()),
        "a closed tab does not come back with a late repeat"
    );
}
