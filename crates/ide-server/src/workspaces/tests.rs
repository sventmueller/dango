use std::path::PathBuf;

use super::*;
use crate::Hub;

fn ask(hub: &Hub, call: WorkspaceCall) -> Reply {
    answer(hub.work(), hub.factory(), call, &crate::origin::client())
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
    hub.terminals()
        .open(spec, &ide_thread::actor::Actor::of(ide_thread::actor::LOCAL))
        .expect("a terminal");
    let ask = |stop| self::ask(&hub, WorkspaceCall::Remove { id: id.clone(), stop });
    assert!(matches!(ask(false), Reply::Refused(why)
        if why.detail::<Vec<String>>(refusal::WORK).is_some_and(|names| names.len() == 1)));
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
    assert!(matches!(ask(true), Reply::Refused(_)), "gone already");
}

/// A factory that never says what it runs.
struct Silent;

impl crate::factory::Factory for Silent {
    fn call(&self, _: ide_leitstand::wire::Call, answer: crate::factory::Answer) {
        answer(None);
    }

    fn client_left(&self, _: u64) {}

    fn running_in(&self, _: PathBuf, answer: Box<dyn FnOnce(Vec<String>) + Send>) {
        drop(answer);
    }
}

#[test]
fn a_workspace_whose_work_nobody_can_tell_stays_with_everything_in_it() {
    let scratch = ide_core::testing::Scratch::new("server-remove-unknown");
    let folder = std::fs::canonicalize(scratch.path()).unwrap();
    let hub = Hub::new("9.9.9", |_| {});
    let id = hub.tabs().list_for_test(&folder, false);
    let mut spec = crate::tab_calls::login_shell(&folder);
    spec.program = ide_wire::TerminalProgram::Command {
        program: "/bin/cat".into(),
        args: Vec::new(),
    };
    hub.terminals()
        .open(spec, &ide_thread::actor::Actor::of(ide_thread::actor::LOCAL))
        .expect("a terminal");
    let ask = || {
        self::ask(
            &hub,
            WorkspaceCall::Remove {
                id: id.clone(),
                stop: true,
            },
        )
    };
    let stays = |why: &str| {
        assert_eq!(hub.tabs().list().workspaces.len(), 1, "{why}");
        assert!(hub.terminals().list().iter().all(|terminal| terminal.running), "{why}");
    };

    let patience = hub.agents().patience();
    hub.agents().set_patience(std::time::Duration::from_millis(20));
    let held = hub.agents().hold();
    assert_eq!(ask(), unknown_work(), "no answer is not no work (E454)");
    stays("the agents' thread did not answer");
    drop(held);
    hub.agents().set_patience(patience);

    hub.set_factory(std::sync::Arc::new(Silent));
    assert_eq!(ask(), unknown_work());
    stays("the factory did not answer");

    hub.set_factory(std::sync::Arc::new(Idle));
    assert_eq!(ask(), Reply::Done);
    assert!(hub.tabs().list().workspaces.is_empty());
}

struct Idle;

impl crate::factory::Factory for Idle {
    fn call(&self, _: ide_leitstand::wire::Call, answer: crate::factory::Answer) {
        answer(None);
    }

    fn client_left(&self, _: u64) {}
}
