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
use ide_wire::frames::{self, Frames};
use ide_wire::{Call, ClientKind, Endpoint, Event, Incoming, Message, Reply, TerminalProgram, TerminalSpec};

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
    let once = ide_thread::ThreadId::new().to_string();
    match client.call(Call::OpenTerminal { spec, once }, WAIT).unwrap() {
        Reply::Terminal(opened) => opened.id,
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
                        frames: None,
                    },
                }
                .to_frame()
                .unwrap(),
            )
            .unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let body = ide_process::framing::read(&mut reader).unwrap().unwrap();
        match Incoming::read(&body) {
            Incoming::Reply { id: 7, reply } => drop(reply.0.map_err(|why| why.reason)?),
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
    assert_eq!(listed.terminals.iter().map(|t| t.id).collect::<Vec<_>>(), vec![id]);
    let mut view = View::attach(&endpoint, id).unwrap();
    assert_eq!(client.call(Call::CloseTerminal { id }, WAIT).unwrap(), Reply::Done);
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), id);
    assert!(view.ended(), "the view's connection ends with the terminal");
    let Reply::Terminals(listed) = client.call(Call::Terminals, WAIT).unwrap() else {
        panic!("no list")
    };
    assert!(listed.terminals.is_empty());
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

/// A framed view of a terminal, as the iPhone has one.
struct Framed {
    stream: std::os::unix::net::UnixStream,
    reader: BufReader<std::os::unix::net::UnixStream>,
}

impl Framed {
    fn attach(endpoint: &Endpoint, id: u64, (columns, rows): (u16, u16)) -> Framed {
        let mut stream = endpoint.connect().unwrap();
        let call = Call::Attach {
            id,
            columns,
            rows,
            frames: Some(Frames { history_bytes: 65_536 }),
        };
        stream
            .write_all(&Message::Call { id: 7, call }.to_frame().unwrap())
            .unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let body = ide_process::framing::read(&mut reader).unwrap().unwrap();
        assert!(matches!(Incoming::read(&body), Incoming::Reply { id: 7, reply } if reply.0.is_ok()));
        Framed { stream, reader }
    }

    fn says(&mut self, kind: u8, payload: &[u8]) {
        self.stream.write_all(&frames::frames(kind, payload)).unwrap();
    }

    fn hears(&mut self) -> (u8, Vec<u8>) {
        frames::read(&mut self.reader).unwrap().unwrap()
    }

    /// The payload of the next frame of `kind`.
    fn next_of(&mut self, kind: u8) -> Vec<u8> {
        loop {
            let (heard, payload) = self.hears();
            if heard == kind {
                return payload;
            }
        }
    }

    fn next_size(&mut self) -> Option<(u16, u16)> {
        frames::size_of(&self.next_of(frames::SIZE))
    }

    /// Reads output until `text` came.
    fn sees(&mut self, text: &str) {
        let mut seen = Vec::new();
        while !String::from_utf8_lossy(&seen).contains(text) {
            seen.extend(self.next_of(frames::OUTPUT));
        }
    }
}

#[test]
fn a_framed_view_starts_with_the_size_and_the_history_and_hears_the_end() {
    let (dir, endpoint) = server();
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let id = open(
        &client,
        spec(dir.path(), "echo early-bird; read line; echo got-$line; read line"),
    );
    assert!(View::attach(&endpoint, id).unwrap().sees("early-bird"));
    let mut phone = Framed::attach(&endpoint, id, (48, 30));
    assert_eq!(phone.hears(), (frames::SIZE, frames::of_size((80, 24))), "not its own");
    let (kind, history) = phone.hears();
    assert_eq!(kind, frames::OUTPUT);
    assert!(String::from_utf8_lossy(&history).contains("early-bird"));
    phone.says(200, b"a kind of a newer client");
    phone.says(frames::ALIVE, b"");
    phone.says(frames::INPUT, b"one\n");
    phone.sees("got-one");
    assert_eq!(client.call(Call::CloseTerminal { id }, WAIT).unwrap(), Reply::Done);
    phone.next_of(frames::ENDED);
    assert!(frames::read(&mut phone.reader).unwrap().is_none(), "nothing follows");
}

#[test]
fn the_size_follows_whoever_typed_last_and_goes_back_when_the_iphone_leaves() {
    let (dir, endpoint) = server();
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let id = open(&client, spec(dir.path(), "while read line; do stty size; done"));
    let mut mac = View::attach(&endpoint, id).unwrap();
    let mut phone = Framed::attach(&endpoint, id, (48, 30));
    let mut other = Framed::attach(&endpoint, id, (60, 20));
    assert_eq!((phone.next_size(), other.next_size()), (Some((80, 24)), Some((80, 24))));
    phone.says(frames::INPUT, b"\n");
    assert_eq!((phone.next_size(), other.next_size()), (Some((48, 30)), Some((48, 30))));
    assert!(mac.sees("30 48"), "the program runs at the iPhone's size");
    mac.stream.write_all(b"\x1b[12;40R\x1b[I").unwrap();
    phone.says(frames::OWN_SIZE, &frames::of_size((30, 40)));
    assert_eq!(
        phone.next_size(),
        Some((30, 40)),
        "what the Mac's emulator answers takes nothing back"
    );
    mac.stream.write_all(b"\n").unwrap();
    assert_eq!(phone.next_size(), Some((80, 24)));
    phone.says(frames::TAKE_SIZE, b"");
    assert_eq!(phone.next_size(), Some((30, 40)));
    assert_eq!(other.next_size(), Some((30, 40)));
    let resized = client.call(
        Call::Resize {
            id,
            columns: 100,
            rows: 35,
        },
        WAIT,
    );
    assert_eq!(resized.unwrap(), Reply::Done);
    drop(phone);
    let mut last = other.next_size();
    while last != Some((100, 35)) {
        assert!(matches!(last, Some((80, 24) | (30, 40))), "{last:?}");
        last = other.next_size();
    }
}
