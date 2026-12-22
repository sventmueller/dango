//! Reaching an adapter on the server of a remote workspace (E216): through the standard streams of the ssh client
//! that runs it there, or through a second client that connects to the Unix socket it listens on there.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use ide_process::{Kind, ProcessId};

use super::Inner;
use crate::remote::scripts::SOCKET_MARK;

/// The streams of a connection to an adapter there.
pub(super) type Streams = (Box<dyn Read + Send>, Box<dyn Write + Send>);

/// Starts `command`, the ssh client that runs the adapter there, through the supervisor and returns the streams the
/// session speaks on, with the socket there for an adapter that `listens`.
pub(super) fn spawn(
    inner: &Arc<Inner>,
    command: Command,
    listens: bool,
) -> io::Result<(ProcessId, Streams, Option<String>)> {
    let spawned = inner
        .supervisor
        .spawn(command, Kind::DebugAdapter, inner.label.clone())?;
    let id = spawned.id;
    let tail = inner.lock().stderr.clone();
    if let Some(stderr) = spawned.stderr {
        let _ = ide_process::tail::collect(stderr, tail.clone());
    }
    let (Some(stdin), Some(stdout)) = (spawned.stdin, spawned.stdout) else {
        inner.supervisor.stop(id, Duration::from_millis(500));
        return Err(io::Error::other("the adapter's pipes are missing"));
    };
    if !listens {
        return Ok((id, (Box::new(stdout), Box::new(stdin)), None));
    }
    let mut stdout = BufReader::new(stdout);
    let Some(socket) = socket_of(&mut stdout) else {
        inner.supervisor.stop(id, Duration::from_millis(500));
        return Err(io::Error::other("the adapter on the server did not start listening"));
    };
    // The standard input stays open, as its end ends the adapter there; what it prints later is only kept for the
    // crash message.
    let _ = ide_process::tail::collect(stdout, tail);
    inner.lock().there_input = Some(stdin);
    match dial(inner, &socket) {
        Ok(streams) => Ok((id, streams, Some(socket))),
        Err(error) => {
            inner.supervisor.stop(id, Duration::from_millis(500));
            Err(error)
        }
    }
}

/// The socket's path, from the line the script prints once the adapter listens.
fn socket_of(stdout: &mut impl BufRead) -> Option<String> {
    let mut line = String::new();
    loop {
        line.clear();
        if stdout.read_line(&mut line).ok()? == 0 {
            return None;
        }
        if let Some(path) = line.trim_end().strip_prefix(SOCKET_MARK) {
            return Some(path.to_string());
        }
    }
}

/// A connection to the adapter's `socket` there, through a client of the master connection the supervisor runs; it
/// ends with the adapter or once the session closes its input.
pub(super) fn dial(inner: &Inner, socket: &str) -> io::Result<Streams> {
    let there = inner
        .there
        .as_ref()
        .ok_or_else(|| io::Error::other("no server to reach the adapter on"))?;
    let spawned = inner
        .supervisor
        .spawn(there.dial(socket), Kind::Tool, format!("{} connection", inner.label))?;
    if let Some(stderr) = spawned.stderr {
        let _ = ide_process::tail::collect(stderr, inner.lock().stderr.clone());
    }
    match (spawned.stdout, spawned.stdin) {
        (Some(reader), Some(writer)) => Ok((Box::new(reader), Box::new(writer))),
        _ => {
            inner.supervisor.stop(spawned.id, Duration::from_millis(500));
            Err(io::Error::other("the connection's pipes are missing"))
        }
    }
}

#[cfg(test)]
#[path = "remote_tests.rs"]
pub(super) mod tests;
