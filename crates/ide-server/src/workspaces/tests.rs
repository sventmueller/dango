use std::path::Path;

use super::*;

#[test]
fn browsing_lists_the_visible_folders_and_stays_in_home() {
    let scratch = ide_core::testing::Scratch::new("server-browse");
    let home = scratch.path().join("home");
    for folder in ["code/app", "code/Lib", "code/.hidden", "Documents"] {
        std::fs::create_dir_all(home.join(folder)).unwrap();
    }
    std::fs::write(home.join("code/file.txt"), "x").unwrap();
    std::fs::create_dir_all(scratch.path().join("outside")).unwrap();

    let Reply::Folders(top) = browse(&home, None) else {
        panic!("no folders");
    };
    assert_eq!(top.folders, ["code", "Documents"]);
    assert_eq!(top.parent, None, "nothing above home");

    let Reply::Folders(code) = browse(&home, Some(Path::new("code"))) else {
        panic!("no folders");
    };
    assert_eq!(code.folders, ["app", "Lib"], "hidden folders and files left out");
    assert_eq!(code.parent, Some(std::fs::canonicalize(&home).unwrap()));

    for outside in [scratch.path().join("outside"), home.join("code/../..")] {
        assert!(
            matches!(browse(&home, Some(&outside)), Reply::Refused { .. }),
            "{}",
            outside.display()
        );
    }
    assert!(matches!(
        browse(&home, Some(Path::new("missing"))),
        Reply::Refused { .. }
    ));
}

#[test]
fn removing_a_workspace_with_running_work_asks_first() {
    let scratch = ide_core::testing::Scratch::new("server-remove-busy");
    let folder = std::fs::canonicalize(scratch.path()).unwrap();
    let hub = Hub::new("9.9.9", |_| {});
    let id = hub.tabs().list_for_test(&folder, false);
    let spec = ide_wire::TerminalSpec {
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
    };
    hub.terminals().open(spec).expect("a terminal");
    let ask = |stop| answer(&hub, Call::RemoveWorkspace { id: id.clone(), stop });
    assert!(matches!(ask(false), Reply::Busy(names) if names.len() == 1));
    assert_eq!(hub.tabs().list().workspaces.len(), 1, "nothing was taken off");
    assert_eq!(ask(true), Reply::Done);
    assert!(hub.tabs().list().workspaces.is_empty());
    assert!(
        hub.terminals()
            .list()
            .iter()
            .all(|terminal| !terminal.running || terminal.cwd != folder),
        "its terminal ended"
    );
    assert!(folder.exists(), "the folder itself stays");
    assert!(matches!(ask(true), Reply::Refused { .. }), "gone already");
}
