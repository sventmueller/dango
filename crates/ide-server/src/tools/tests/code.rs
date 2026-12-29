//! Who answers the tools that only read code: the app that has the project open or the server itself.

use ide_companion::wire::WindowCall;
use ide_companion::{Report, ReportedWorkspace};
use ide_mcp::wire::Call as Wire;
use ide_wire::capability::{TOOLS, WINDOW};

use super::*;

const OF_APP: &str = "app, which know the unsaved text";
const OF_SERVER: &str = "server, which read the files on disk";

/// A file no language server is for, so that the tests start none of this machine.
fn asked(served: &Served) -> Result<String, String> {
    std::fs::write(served.folder.join("notes.unknown"), "sum\n").expect("written");
    let place = json!({"path": "notes.unknown", "line": 1, "symbol": "sum"});
    served.unasked(served.inside(&served.thread), "definition", place)
}

/// `client` says that a window of it shows the project.
fn opens(served: &Served, client: &Client) {
    let shown = ReportedWorkspace {
        client: "local-7.1".into(),
        folder: served.folder.clone(),
        name: "shop".into(),
        trusted: true,
        ..ReportedWorkspace::default()
    };
    let report = Report {
        workspaces: vec![shown],
        companion: false,
        accounts: None,
    };
    assert_eq!(client.addon(WINDOW, &WindowCall::Report(report), WAIT), Ok(None));
}

fn answers(errand: &Errand) -> Content {
    assert!(matches!(errand, Errand::Carry(_)), "{errand:?}");
    Content::of(&Outcome::text("shop.rs:1:1")).expect("serializes")
}

#[test]
fn the_server_answers_until_an_app_opens_the_project_and_again_once_it_closed() {
    let served = Served::new("tools-code");
    let why = asked(&served).expect_err("no server is for that file");
    assert!(why.contains(OF_SERVER) && !why.contains("not open now"), "{why}");

    let (app, heard) = served.app(answers);
    let why = asked(&served).expect_err("the app shows another project");
    assert!(why.contains(OF_SERVER), "{why}");
    opens(&served, &app);
    let told = asked(&served).expect("the app answers");
    assert!(told.starts_with("shop.rs:1:1\n") && told.contains(OF_APP), "{told}");
    assert!(matches!(heard.recv_timeout(WAIT), Ok(Errand::Carry(_))));

    drop(app);
    served.clients.recv_timeout(WAIT).expect("the app left");
    let why = asked(&served).expect_err("no server is for that file");
    assert!(why.contains(OF_SERVER), "{why}");
}

#[test]
fn a_server_without_an_app_of_its_own_answers_itself_though_one_shows_the_project() {
    let served = Served::new("tools-code-alone");
    super::super::code::start(&served.hub, true);
    let (app, heard) = served.app(answers);
    opens(&served, &app);
    let runs = Wire::LanguageServers {
        folder: served.folder.clone(),
        runs: true,
    };
    assert!(app.addon(TOOLS, &runs, WAIT).is_ok());
    let why = asked(&served).expect_err("no server is for that file");
    assert!(why.contains(OF_SERVER), "{why}");
    assert!(heard.try_recv().is_err(), "the app hears nothing");
}

#[test]
fn an_app_claims_the_servers_of_a_project_until_it_says_otherwise_or_leaves() {
    let served = Served::new("tools-code-claims");
    let (app, _heard) = served.app(answers);
    let says = |runs| {
        let folder = served.folder.clone();
        let said = app.addon(TOOLS, &Wire::LanguageServers { folder, runs }, WAIT);
        assert!(said.is_ok(), "{said:?}");
    };
    let claimed = || {
        let host = served
            .hub
            .tool_server()
            .code
            .host
            .get()
            .expect("made by the first word");
        host.claimed_by(&served.folder).is_some()
    };
    says(true);
    assert!(claimed());
    says(false);
    assert!(!claimed());
    says(true);
    drop(app);
    served.clients.recv_timeout(WAIT).expect("the app left");
    assert!(!claimed(), "its servers are gone with it");
}
