//! The plan's usage windows of an account, read from a short-lived app-server that opens no thread.
//!
//! It shares the framing of the session's transport (`wire`), not its client: that one lives in a session's state,
//! with a bounded writer, a register of waiting requests and timers, while this one asks two questions in a row.

use std::io::{BufReader, Write};
use std::process::{ChildStderr, ChildStdin, ChildStdout};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant, SystemTime};

use ide_process::Supervisor;
use ide_thread::{RateLimit, Update};
use serde_json::Value;

use crate::launch::Launch;
use crate::protocol::{RateLimitsNotification, method};
use crate::session::{CodexError, SessionError, initialize_params};
use crate::wire::{Id, Message};

/// The longest line read from the probe's server.
const MAX_LINE: usize = 16 * 1024 * 1024;

const INITIALIZE: i64 = 1;
const READ: i64 = 2;

/// The plan's usage windows of the account `launch`'s environment signs in with, read from a `codex app-server` of its own without opening a thread; blocks up to `timeout`, so worker threads only.
pub fn read_usage(supervisor: &Supervisor, launch: &Launch, timeout: Duration) -> Result<Vec<RateLimit>, SessionError> {
    if let Some(known) = launch.version {
        crate::version::check(Some(known))?;
    }
    let command = if launch.shared {
        let mut own = launch.clone();
        own.shared = false;
        own.command()
    } else {
        launch.command()
    };
    let started = ide_agent_core::spawn(supervisor, &launch.program, command, "Codex usage")?;
    drain(started.stderr);
    let result = match listen(started.stdout) {
        Ok(lines) => converse(started.stdin, &lines, Instant::now() + timeout),
        Err(error) => {
            drop(started.stdin);
            Err(error)
        }
    };
    supervisor.stop(started.id, ide_agent_core::END_GRACE);
    let answer: RateLimitsNotification = ide_agent_core::json::read(&result?);
    Ok(
        crate::mapping::rate_limit_snapshot(&answer.rate_limits, SystemTime::now())
            .into_iter()
            .filter_map(|update| match update {
                Update::RateLimit(limit) => Some(limit),
                _ => None,
            })
            .collect(),
    )
}

/// The handshake and the one request; stdin closes when it returns.
fn converse(mut stdin: ChildStdin, lines: &Receiver<Message>, deadline: Instant) -> Result<Value, SessionError> {
    send(
        &mut stdin,
        &request(INITIALIZE, method::INITIALIZE, initialize_params()),
    )?;
    answer(lines, INITIALIZE, deadline)?;
    let initialized = Message::Notification {
        method: method::INITIALIZED.into(),
        params: Value::Null,
    };
    send(&mut stdin, &initialized)?;
    send(
        &mut stdin,
        &request(READ, method::ACCOUNT_RATE_LIMITS_READ, Value::Null),
    )?;
    answer(lines, READ, deadline)
}

fn request(id: i64, method: &str, params: Value) -> Message {
    Message::Request {
        id: Id::Number(id),
        method: method.into(),
        params,
    }
}

fn send(stdin: &mut ChildStdin, message: &Message) -> Result<(), SessionError> {
    let mut line = message.encode().into_bytes();
    line.push(b'\n');
    stdin.write_all(&line).and_then(|()| stdin.flush()).map_err(|error| {
        ide_core::diag::report("writing to Codex's usage server", &error);
        SessionError::Closed
    })
}

/// The answer to the request `id`, skipping notifications, the server's own requests and other answers.
fn answer(lines: &Receiver<Message>, id: i64, deadline: Instant) -> Result<Value, SessionError> {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match lines.recv_timeout(left) {
            Ok(Message::Response {
                id: Id::Number(n),
                result,
            }) if n == id => return Ok(result),
            Ok(Message::Error {
                id: Some(Id::Number(n)),
                error,
            }) if n == id => return Err(SessionError::Own(CodexError::Server(error))),
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => return Err(SessionError::Timeout),
            Err(RecvTimeoutError::Disconnected) => return Err(SessionError::Closed),
        }
    }
}

/// The server's messages, read on a thread of their own until its output ends.
fn listen(stdout: ChildStdout) -> Result<Receiver<Message>, SessionError> {
    let (tx, rx) = channel();
    ide_core::thread::detach("codex usage", move || {
        let mut reader = BufReader::new(stdout);
        ide_agent_core::lines::read_lines(&mut reader, MAX_LINE, "codex usage", |text| {
            if let Some(message) = Message::parse(text) {
                // Nobody listens any more once the answer came.
                let _ = tx.send(message);
            }
        });
    })
    .map_err(|unstarted| SessionError::NotStarted(unstarted.error.into()))?;
    Ok(rx)
}

/// Reads the server's error output away, so a full pipe never holds it up.
fn drain(mut stderr: ChildStderr) {
    let drained = ide_core::thread::detach("codex usage stderr", move || {
        // Only that the pipe empties counts, and it ends with the process.
        let _ = std::io::copy(&mut stderr, &mut std::io::sink());
    });
    if let Err(unstarted) = drained {
        ide_core::diag::report("reading the error output of Codex's usage server", unstarted.error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_answer_to_the_request_counts() {
        let (tx, rx) = channel();
        let note = Message::Notification {
            method: "account/rateLimits/updated".into(),
            params: Value::Null,
        };
        let other = Message::Response {
            id: Id::Number(INITIALIZE),
            result: Value::Null,
        };
        let mine = Message::Response {
            id: Id::Number(READ),
            result: serde_json::json!({"rateLimits": {}}),
        };
        for message in [note, other, mine] {
            tx.send(message).unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        assert_eq!(answer(&rx, READ, deadline), Ok(serde_json::json!({"rateLimits": {}})));
        assert_eq!(answer(&rx, READ, Instant::now()), Err(SessionError::Timeout));
        drop(tx);
        assert_eq!(answer(&rx, READ, deadline), Err(SessionError::Closed));
    }
}
