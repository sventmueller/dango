//! Terminals the server holds: started by a call, joined by views over their own connections, ended for all.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

use std::io::{BufReader, Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ide_server::{Client, Hub};
use ide_wire::{Call, ClientKind, Endpoint, Event, Message, Reply, TerminalProgram, TerminalSpec};

const WAIT: Duration = Duration::from_secs(10);

fn server() -> (ide_core::testing::Scratch, Endpoint) {
    let dir = ide_core::testing::Scratch::new("server-terminals");
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = Hub::new("9.9.9", |_| {});
    ide_server::serve(endpoint.listen().unwrap(), hub).unwrap();
    (dir, endpoint)
}

fn spec(dir: &std::path::Path, script: &str) -> TerminalSpec {
    TerminalSpec {
        program: TerminalProgram::Command {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
        },
        cwd: dir.to_path_buf(),
        columns: 80,
        rows: 24,
        env: vec![("PATH".into(), "/usr/bin:/bin".into())],
        shell_integration: false,
        ssh_integration: false,
        scrollback: 1000,
        name: None,
    }
}

fn open(client: &Client, spec: TerminalSpec) -> u64 {
    match client.call(Call::OpenTerminal(spec), WAIT).unwrap() {
        Reply::Terminal { id, .. } => id,
        other => panic!("no terminal: {other:?}"),
    }
}

/// A view of terminal `id`: its connection and what came of it.
struct View {
    stream: std::os::unix::net::UnixStream,
    reader: BufReader<std::os::unix::net::UnixStream>,
    seen: Vec<u8>,
}

impl View {
    fn attach(endpoint: &Endpoint, id: u64) -> Result<View, String> {
        let mut stream = endpoint.connect().unwrap();
        stream
            .write_all(
                &Message::Call {
                    id: 7,
                    call: Call::Attach {
                        id,
                        columns: 80,
                        rows: 24,
                    },
                }
                .to_frame(),
            )
            .unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let body = ide_process::framing::read(&mut reader).unwrap().unwrap();
        match Message::from_body(&body).unwrap() {
            Message::Reply {
                id: 7,
                reply: Reply::Attached,
            } => {}
            Message::Reply {
                reply: Reply::Refused { reason },
                ..
            } => return Err(reason),
            other => panic!("unexpected {other:?}"),
        }
        stream.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
        Ok(View {
            stream,
            reader,
            seen: Vec::new(),
        })
    }

    fn sees(&mut self, text: &str) -> bool {
        let deadline = Instant::now() + WAIT;
        let mut buffer = [0u8; 4096];
        while Instant::now() < deadline {
            if String::from_utf8_lossy(&self.seen).contains(text) {
                return true;
            }
            match self.reader.read(&mut buffer) {
                Ok(0) => return String::from_utf8_lossy(&self.seen).contains(text),
                Ok(read) => self.seen.extend_from_slice(&buffer[..read]),
                Err(_) => {}
            }
        }
        false
    }

    fn ended(&mut self) -> bool {
        let deadline = Instant::now() + WAIT;
        let mut buffer = [0u8; 4096];
        while Instant::now() < deadline {
            match self.reader.read(&mut buffer) {
                Ok(0) => return true,
                Ok(read) => self.seen.extend_from_slice(&buffer[..read]),
                Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => return true,
                Err(_) => {}
            }
        }
        false
    }
}

#[test]
fn a_view_gets_what_came_before_it_and_its_keys_reach_the_program() {
    let (dir, endpoint) = server();
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let id = open(
        &client,
        spec(dir.path(), "echo early-bird; while read line; do echo got-$line; done"),
    );
    let mut first = View::attach(&endpoint, id).unwrap();
    assert!(first.sees("early-bird"));
    first.stream.write_all(b"one\n").unwrap();
    assert!(first.sees("got-one"));

    let mut second = View::attach(&endpoint, id).unwrap();
    assert!(
        second.sees("early-bird") && second.sees("got-one"),
        "a later view gets the history"
    );
    second.stream.write_all(b"two\n").unwrap();
    assert!(
        first.sees("got-two") && second.sees("got-two"),
        "both views follow the program"
    );
}

#[test]
fn closing_ends_the_terminal_for_its_views_and_tells_the_clients() {
    let (dir, endpoint) = server();
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let (tx, rx) = mpsc::channel();
    client.on_event(move |event| {
        if let Some(Event::TerminalEnded { id, .. }) = event {
            let _ = tx.send(id);
        }
    });
    let id = open(&client, spec(dir.path(), "cat"));
    let Reply::Terminals(listed) = client.call(Call::Terminals, WAIT).unwrap() else {
        panic!("no list")
    };
    assert_eq!(listed.iter().map(|t| t.id).collect::<Vec<_>>(), vec![id]);
    let mut view = View::attach(&endpoint, id).unwrap();
    assert_eq!(client.call(Call::CloseTerminal { id }, WAIT).unwrap(), Reply::Done);
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), id);
    assert!(view.ended(), "the view's connection ends with the terminal");
    let Reply::Terminals(listed) = client.call(Call::Terminals, WAIT).unwrap() else {
        panic!("no list")
    };
    assert!(listed.is_empty());
    assert!(
        View::attach(&endpoint, id).is_err(),
        "an ended terminal cannot be joined"
    );
}

#[test]
fn an_ordinary_client_still_talks_after_the_server_read_its_first_call_itself() {
    let (_dir, endpoint) = server();
    let client = Client::connect(&endpoint, ClientKind::Cli, "1").unwrap();
    assert!(matches!(client.call(Call::Status, WAIT).unwrap(), Reply::Status(_)));
    assert!(matches!(
        client.call(
            Call::Resize {
                id: 99,
                columns: 1,
                rows: 1
            },
            WAIT
        ),
        Err(ide_server::CallError::Refused(_))
    ));
}

#[test]
fn clients_hear_what_runs_in_front_of_a_terminal() {
    let (dir, endpoint) = server();
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let (tx, rx) = mpsc::channel();
    client.on_event(move |event| {
        // Only a front with the terminal's process number counts, so the test fails without one.
        if let Some(Event::TerminalFront { id, front, pid, .. }) = event
            && pid != 0
        {
            let _ = tx.send((id, front));
        }
    });
    let id = open(&client, spec(dir.path(), "exec sleep 30"));
    let deadline = Instant::now() + WAIT;
    let mut seen = Vec::new();
    while Instant::now() < deadline {
        if let Ok(heard) = rx.recv_timeout(Duration::from_millis(100)) {
            seen.push(heard);
        }
        if seen.contains(&(id, ide_wire::TerminalFront::Other("sleep".into()))) {
            break;
        }
    }
    assert!(
        seen.contains(&(id, ide_wire::TerminalFront::Other("sleep".into()))),
        "{seen:?}"
    );
    let late = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let (tx, rx) = mpsc::channel();
    late.on_event(move |event| {
        if let Some(Event::TerminalFront { id, .. }) = event {
            let _ = tx.send(id);
        }
    });
    assert_eq!(
        rx.recv_timeout(WAIT).ok(),
        Some(id),
        "a client that comes later hears it too"
    );
}
