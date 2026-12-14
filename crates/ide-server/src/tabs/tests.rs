use ide_companion::ReportedWorkspace;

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
fn the_workspaces_and_their_server_tabs_outlive_the_client_and_a_restart() {
    let dir = ide_core::testing::Scratch::new("tabs-kept");
    let file = dir.path().join("server-state.json");
    let tabs = Tabs::default();
    tabs.keep_in(file.clone());
    let adopt = tabs.report(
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
    assert!(adopt.is_empty());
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
fn a_session_opened_without_a_client_is_adopted_by_the_next_one() {
    let tabs = Tabs::default();
    tabs.opened(
        Path::new("/w/app"),
        Tab::pending(
            Kind::Agent,
            "Neu",
            Backing::Agent(String::new()),
            Some("claude".into()),
            Some(42),
        ),
    );
    assert!(
        tabs.report(1, report("/w/app", Vec::new())).is_empty(),
        "nothing to open before the agent named its session"
    );
    tabs.named(42, "conv-42");
    let adopt = tabs.report(1, report("/w/app", Vec::new()));
    assert_eq!(
        adopt,
        [Adopt::Agent {
            folder: "/w/app".into(),
            agent: "claude".into(),
            session: "conv-42".into(),
            title: "Neu".into(),
        }]
    );
    let shown = tabs.report(
        1,
        report(
            "/w/app",
            vec![reported_tab("a9", Kind::Agent, Backing::Agent("conv-42".into()))],
        ),
    );
    assert!(shown.is_empty(), "once the client shows it, it is no longer pending");
    let kept = tabs.kept();
    assert_eq!(kept.workspaces[0].tabs.len(), 1);
    assert!(!kept.workspaces[0].tabs[0].pending);
    assert_eq!(
        kept.workspaces[0].tabs[0].session,
        Some(42),
        "the server's number stays known"
    );
}

#[test]
fn a_pending_terminal_survives_a_report_from_another_folder() {
    let tabs = Tabs::default();
    tabs.opened(
        Path::new("/w/other"),
        Tab::pending(Kind::Terminal, "zsh", Backing::Terminal(3), None, None),
    );
    let adopt = tabs.report(1, report("/w/app", Vec::new()));
    assert_eq!(
        adopt,
        [Adopt::Terminal {
            folder: "/w/other".into(),
            id: 3
        }]
    );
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
fn a_held_workspace_the_mac_trusts_runs_its_orders_on_this_server() {
    let tabs = Tabs::default();
    let held = |folder: &str, trusted: bool| ide_wire::HeldWorkspace {
        folder: folder.into(),
        name: folder.into(),
        trusted,
    };
    tabs.hold(
        "Mac",
        vec![held("work", true), held("other", false)],
        Path::new("/home/me"),
        true,
    );
    assert_eq!(tabs.kept().order_folders(), vec![PathBuf::from("/home/me/work")]);
}

#[test]
fn a_workspace_no_mac_holds_any_more_goes_from_a_server_only_macs_fill() {
    let held = |folder: &str| ide_wire::HeldWorkspace {
        folder: folder.into(),
        name: folder.into(),
        trusted: true,
    };
    let folders = |tabs: &Tabs| -> Vec<PathBuf> { tabs.kept().workspaces.iter().map(|w| w.folder.clone()).collect() };
    let home = Path::new("/home/me");
    let linux = Tabs::default();
    linux.hold("Mac", vec![held("work"), held("")], home, true);
    linux.hold("Other Mac", vec![held("work")], home, true);
    linux.hold("Mac", vec![held("work")], home, true);
    assert_eq!(
        folders(&linux),
        [PathBuf::from("/home/me/work")],
        "the home folder the Mac closed goes, the folder another Mac holds stays"
    );
    linux.hold("Mac", Vec::new(), home, true);
    linux.hold("Other Mac", Vec::new(), home, true);
    assert!(folders(&linux).is_empty(), "{:?}", folders(&linux));

    let mac = Tabs::default();
    mac.hold("Mac", vec![held("work")], home, false);
    mac.hold("Mac", Vec::new(), home, false);
    assert_eq!(
        folders(&mac),
        [PathBuf::from("/home/me/work")],
        "a Mac's server keeps the trusted folder, whose orders run without its app (E301)"
    );
}
