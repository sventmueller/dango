use std::path::{Path, PathBuf};

use ide_companion::{Backing, Kind, Report, ReportedTab, ReportedWorkspace, Status};

use super::*;

fn reported_tab(client: &str, kind: Kind, backing: Backing) -> ReportedTab {
    ReportedTab {
        client: client.into(),
        kind,
        title: client.into(),
        detail: String::new(),
        status: Status::Idle,
        agent: (kind == Kind::Agent).then(|| "claude".into()),
        finished: 0,
        backing,
        thread: None,
        modes: Vec::new(),
        sandboxed: false,
        command: None,
        tab: None,
    }
}

fn report(folder: &str, tabs: Vec<ReportedTab>) -> Report {
    Report {
        workspaces: vec![ReportedWorkspace {
            client: format!("local-{folder}"),
            folder: folder.into(),
            name: folder.trim_start_matches('/').into(),
            path: folder.into(),
            trusted: true,
            tabs,
            unsaved: vec![format!("{folder}/a.rs").into()],
            ..ReportedWorkspace::default()
        }],
        companion: true,
        accounts: None,
    }
}

#[test]
fn a_session_gets_a_number_every_client_reads_exactly() {
    let floor = state_file::session_floor();
    assert!(floor > ide_wire::SERVER_SESSIONS && floor < ide_wire::SERVER_SESSIONS << 1);
    assert!(
        floor << 1 < ide_core::json::LARGEST_NUMBER,
        "also as that of another computer"
    );
}

#[test]
fn the_workspaces_and_their_server_tabs_outlive_the_client_and_a_restart() {
    let dir = ide_core::testing::Scratch::new("tabs-kept");
    let file = dir.path().join("server-state.json");
    let tabs = Tabs::default();
    tabs.keep_in(file.clone());
    tabs.report(
        1,
        report(
            "/w/app",
            vec![
                reported_tab("t1", Kind::Terminal, Backing::Terminal(7)),
                reported_tab("a1", Kind::Agent, Backing::Agent("conv".into())),
                reported_tab("o1", Kind::Order, Backing::Client),
            ],
        ),
    );
    assert_eq!(
        tabs.unsaved(Path::new("/w/app")),
        Some(vec![PathBuf::from("/w/app/a.rs")])
    );

    tabs.client_gone(1);
    let kept = tabs.kept();
    assert_eq!(kept.workspaces.len(), 1);
    let backings: Vec<&Backing> = kept.workspaces[0].tabs.iter().map(|tab| &tab.backing).collect();
    assert_eq!(backings, [&Backing::Terminal(7), &Backing::Agent("conv".into())]);
    assert_eq!(
        tabs.unsaved(Path::new("/w/app")),
        None,
        "no information without a client"
    );

    let again = Tabs::default();
    again.keep_in(file);
    let read = again.kept();
    assert_eq!(read.workspaces[0].folder, PathBuf::from("/w/app"));
    assert_eq!(read.workspaces[0].tabs.len(), 2);
    assert!(read.workspaces[0].live.is_none());
}

#[test]
fn a_session_opened_without_a_client_learns_its_conversation_and_is_found_by_the_client_that_shows_it() {
    let tabs = Tabs::default();
    let backing = Backing::Agent(String::new());
    let tab = Tab::new(Kind::Agent, "Neu", backing, Some("claude".into()), Some(42));
    tabs.opened(Path::new("/w/app"), tab);
    tabs.named(42, "conv-42");
    let shown = reported_tab("a9", Kind::Agent, Backing::Agent("conv-42".into()));
    tabs.report(1, report("/w/app", vec![shown]));
    let kept = tabs.kept();
    assert_eq!(kept.workspaces[0].tabs.len(), 1);
    assert_eq!(
        kept.workspaces[0].tabs[0].session,
        Some(42),
        "the server's number stays known"
    );
}

#[test]
fn a_terminal_survives_a_report_from_another_folder() {
    let tabs = Tabs::default();
    let terminal = Tab::new(Kind::Terminal, "zsh", Backing::Terminal(3), None, None);
    tabs.opened(Path::new("/w/other"), terminal);
    tabs.report(1, report("/w/app", Vec::new()));
    assert_eq!(tabs.kept().workspaces.len(), 2);
    tabs.prune(|tab| tab.backing != Backing::Terminal(3));
    assert_eq!(
        tabs.kept().workspaces.len(),
        1,
        "an ended terminal takes its workspace with it"
    );
}

#[test]
fn a_trusted_folder_with_orders_stays_after_the_client_and_a_restart_for_the_factory_to_attach() {
    let dir = ide_core::testing::Scratch::new("tabs-orders");
    let file = dir.path().join("server-state.json");
    let tabs = Tabs::default();
    tabs.keep_in(file.clone());
    let mut reported = report("/w/app", Vec::new());
    let with_orders = |folder: &str, trusted: bool, remote: Option<&str>| ReportedWorkspace {
        client: format!("local-{folder}"),
        folder: folder.into(),
        trusted,
        remote: remote.map(str::to_owned),
        orders: true,
        ..ReportedWorkspace::default()
    };
    reported.workspaces = vec![
        with_orders("/w/app", true, None),
        with_orders("/w/untrusted", false, None),
        with_orders("/w/remote", true, Some("host")),
    ];
    tabs.report(1, reported);
    tabs.client_gone(1);
    tabs.prune(|_| true);
    assert_eq!(tabs.kept().order_folders(), [PathBuf::from("/w/app")]);
    assert_eq!(tabs.kept().workspaces.len(), 1, "the others had nothing to keep");

    let again = Tabs::default();
    again.keep_in(file);
    assert_eq!(again.kept().order_folders(), [PathBuf::from("/w/app")]);
}

#[test]
fn a_folder_with_orders_stays_when_its_window_closes() {
    let tabs = Tabs::default();
    let mut both = report("/w/app", Vec::new());
    both.workspaces = ["/w/app", "/w/lib"]
        .into_iter()
        .map(|folder| ReportedWorkspace {
            client: format!("local-{folder}"),
            folder: folder.into(),
            trusted: true,
            orders: true,
            ..ReportedWorkspace::default()
        })
        .collect();
    tabs.report(1, both.clone());
    both.workspaces
        .retain(|workspace| workspace.folder.as_path() == std::path::Path::new("/w/app"));
    tabs.report(1, both);
    assert_eq!(
        tabs.kept().order_folders(),
        [PathBuf::from("/w/app"), PathBuf::from("/w/lib")],
        "closing a window pauses no order (stage 4), so its folder stays for the iPhone"
    );
}

#[test]
fn what_only_a_client_says_is_not_written_and_a_change_put_off_is_kept() {
    let dir = ide_core::testing::Scratch::new("tabs-unchanged");
    let file = dir.path().join("server-state.json");
    let tabs = Tabs::default();
    tabs.keep_in(file.clone());
    let mut reported = report(
        "/w/app",
        vec![reported_tab("a1", Kind::Agent, Backing::Agent("conv".into()))],
    );
    tabs.report(1, reported.clone());
    std::fs::remove_file(&file).unwrap();
    reported.workspaces[0].unsaved.clear();
    tabs.report(1, reported);
    assert_eq!(
        tabs.unsaved(Path::new("/w/app")),
        Some(Vec::new()),
        "the clients see it"
    );
    assert!(!file.exists(), "the file would say the same");

    let number = tabs.kept().sessions + 5;
    tabs.numbered(number);
    tabs.flush();
    let again = Tabs::default();
    again.keep_in(file);
    assert!(again.kept().sessions >= number);
    assert_eq!(again.kept().workspaces.len(), 1);
}
