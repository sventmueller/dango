//! Reaching an adapter there with `/bin/sh` of this Mac standing in for the server: the streams of the client that runs
//! it, the socket line of one that listens, and the connection through a second client.

use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use ide_process::Supervisor;
use ide_process::tail::Tail;
use serde_json::Map;

use super::{dial, socket_of, spawn};
use crate::adapter::AdapterKind;
use crate::launch::LaunchConfig;
use crate::remote::There;
use crate::session::progress::Course;
use crate::session::{Inner, Reach, STDERR_KEPT, Setup, Shared, Sink};
use crate::types::{Capabilities, Request, SessionId, State};

/// A server whose second client prints the socket it was asked for and then echoes what it gets.
struct Local {
    piped: bool,
}

impl There for Local {
    fn there(&self, _path: &Path) -> Option<PathBuf> {
        None
    }

    fn here(&self, _path: &Path) -> Option<PathBuf> {
        None
    }

    fn shell(&self, script: &str) -> Command {
        sh(script)
    }

    fn dial(&self, socket: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "printf 'dialed %s\\n' \"$0\"; exec cat", socket]);
        if self.piped {
            command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
        } else {
            command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        }
        command
    }
}

fn sh(script: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn inner(there: Option<Arc<dyn There>>) -> Arc<Inner> {
    inner_with(there, Arc::new(|_, _| {}))
}

/// A session that has not started, with `there` and telling its events to `sink`.
pub(in crate::session) fn inner_with(there: Option<Arc<dyn There>>, sink: Sink) -> Arc<Inner> {
    Arc::new(Inner {
        id: SessionId(1),
        config: LaunchConfig {
            name: "app".into(),
            kind: AdapterKind::Lldb,
            request: Request::Launch,
            arguments: Map::new(),
            process_pick: false,
        },
        kind: AdapterKind::Lldb,
        label: "lldb-dap there".into(),
        supervisor: Supervisor::new(),
        sink,
        shared: Mutex::new(Shared {
            state: State::Starting,
            capabilities: Capabilities::default(),
            connection: None,
            adapter: None,
            stderr: Arc::new(Mutex::new(Tail::new(STDERR_KEPT))),
            program: None,
            in_terminal: false,
            exit_code: None,
            course: Course::default(),
            stops: 0,
            threads: Vec::new(),
            setup: Setup::default(),
            children: Vec::new(),
            reach: Reach::Single,
            there_input: None,
        }),
        changed: Condvar::new(),
        record: None,
        there,
    })
}

fn line(reader: &mut impl Read) -> String {
    let mut byte = [0u8; 1];
    let mut text = Vec::new();
    while reader.read(&mut byte).unwrap() == 1 && byte[0] != b'\n' {
        text.push(byte[0]);
    }
    String::from_utf8(text).unwrap()
}

#[test]
fn the_socket_is_read_from_the_line_with_the_mark_and_none_without_one() {
    let printed = "starting\n\u{1e}dap /tmp/dap-1/socket\nlater\n";
    assert_eq!(
        socket_of(&mut BufReader::new(printed.as_bytes())).as_deref(),
        Some("/tmp/dap-1/socket")
    );
    assert_eq!(socket_of(&mut BufReader::new("starting\nended\n".as_bytes())), None);
    assert_eq!(socket_of(&mut BufReader::new(&b""[..])), None);
}

#[test]
fn an_adapter_on_its_standard_streams_is_spoken_to_through_the_client_that_runs_it() {
    let inner = inner(None);
    let (id, (mut reader, mut writer), socket) = spawn(&inner, sh("exec cat"), false).unwrap();
    assert_eq!(socket, None);
    writeln!(writer, "Content-Length: 2").unwrap();
    writer.flush().unwrap();
    assert_eq!(line(&mut reader), "Content-Length: 2");
    assert!(inner.lock().there_input.is_none());
    inner.supervisor.stop(id, Duration::from_millis(500));
}

#[test]
fn a_client_without_pipes_is_refused() {
    let inner = inner(None);
    let mut command = sh("exec cat");
    command.stdin(Stdio::null());
    let error = spawn(&inner, command, false).err().unwrap();
    assert_eq!(error.to_string(), "the adapter's pipes are missing");
}

#[test]
fn a_listening_adapter_is_reached_through_a_second_client_to_its_socket_and_keeps_its_input_open() {
    let inner = inner(Some(Arc::new(Local { piped: true })));
    let adapter = sh("printf 'starting\\n\\036dap /tmp/dap-2/socket\\n'; echo 'gone' >&2; exec cat >/dev/null");
    let (id, (mut reader, mut writer), socket) = spawn(&inner, adapter, true).unwrap();
    assert_eq!(socket.as_deref(), Some("/tmp/dap-2/socket"));
    assert_eq!(line(&mut reader), "dialed /tmp/dap-2/socket");
    writeln!(writer, "ping").unwrap();
    writer.flush().unwrap();
    assert_eq!(line(&mut reader), "ping");
    let input = inner.lock().there_input.take();
    assert!(input.is_some(), "the adapter's input stays open while the session runs");
    drop((writer, input));
    inner.supervisor.stop(id, Duration::from_millis(500));
}

#[test]
fn a_listening_adapter_that_names_no_socket_or_cannot_be_dialled_fails_to_start() {
    let silent = inner(Some(Arc::new(Local { piped: true })));
    let error = spawn(&silent, sh("echo 'no debugger here'"), true).err().unwrap();
    assert_eq!(error.to_string(), "the adapter on the server did not start listening");

    let nowhere = inner(None);
    let error = spawn(&nowhere, sh("printf '\\036dap /tmp/dap-3/socket\\n'; exec cat"), true)
        .err()
        .unwrap();
    assert_eq!(error.to_string(), "no server to reach the adapter on");
    assert!(nowhere.lock().there_input.is_some());
    drop(nowhere.lock().there_input.take());
}

#[test]
fn a_second_client_without_pipes_is_refused() {
    let inner = inner(Some(Arc::new(Local { piped: false })));
    let error = dial(&inner, "/tmp/dap-4/socket").err().unwrap();
    assert_eq!(error.to_string(), "the connection's pipes are missing");
}
