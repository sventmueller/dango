//! What happens to a server while its process starts, against the fake server in `support/fake_server.rs`.

#![expect(
    clippy::unwrap_used,
    reason = "test helpers, which the allow-*-in-tests settings miss"
)]

use std::path::Path;
use std::sync::Mutex;
use std::sync::mpsc::channel;
use std::time::Duration;

use ide_lsp::{Server, ServerConfig, Status};
use ide_process::Supervisor;

const WAIT: Duration = Duration::from_secs(10);

struct Fixture {
    supervisor: Supervisor,
    server: Server,
    _root: ide_core::testing::Scratch,
}

fn start(name: &str) -> Fixture {
    let supervisor = Supervisor::new();
    let root = ide_core::testing::scratch(&format!("lsp-starting-{name}"));
    let env = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
    let mut config = ServerConfig::new("fake", Path::new(env!("CARGO_BIN_EXE_ide-lsp-fake-server")), &root, env);
    config.stop_grace = Duration::from_millis(500);
    let server = Server::start(&supervisor, config, |_| {}).unwrap();
    assert!(server.wait_until_running(WAIT), "the fake server did not start");
    Fixture {
        supervisor,
        server,
        _root: root,
    }
}

/// Does `meanwhile` with the server of `f` while its next process starts, once; that process's number.
fn while_it_starts(f: &Fixture, meanwhile: fn(&Server)) -> ide_process::ProcessId {
    let (tx, rx) = channel();
    let once = Mutex::new(Some(f.server.clone()));
    let _listening = f.supervisor.subscribe(move |event| {
        if let ide_process::Event::Started(info) = event
            && let Some(server) = once.lock().unwrap().take()
        {
            meanwhile(&server);
            let _ = tx.send(info.id);
        }
    });
    f.server.restart();
    let started = rx.recv_timeout(WAIT);
    assert!(
        started.is_ok(),
        "starting a process keeps others from the server's state"
    );
    started.unwrap()
}

#[test]
fn a_stop_while_the_process_starts_leaves_no_server_behind() {
    let f = start("stop");
    let started = while_it_starts(&f, |server| {
        server.stop();
        assert_eq!(server.status(), Status::Stopped);
    });
    assert!(f.supervisor.wait(started, WAIT).is_some(), "it ends at once");
    assert_eq!(f.server.status(), Status::Stopped);
    assert_eq!(f.server.process(), None);
}

#[test]
fn a_restart_while_the_process_starts_leaves_one_server() {
    let f = start("restart");
    let overtaken = while_it_starts(&f, Server::restart);
    assert!(f.supervisor.wait(overtaken, WAIT).is_some(), "the overtaken one ends");
    assert!(f.server.wait_until_running(WAIT));
    assert_ne!(f.server.process(), Some(overtaken));
    assert_eq!(f.supervisor.running().len(), 1);
}
