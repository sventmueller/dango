//! Whether a project's TypeScript compiler speaks the protocol, asked by starting it.

use std::path::Path;
use std::time::Duration;

use ide_process::{Kind, Supervisor};
use serde_json::{Value, json};

use crate::encoding::Encoding;
use crate::error::Error;
use crate::rpc::{Connection, Handler, Responder};

/// How long the TypeScript compiler may take to answer `initialize` when probed.
const PROBE_TIMEOUT: Duration = Duration::from_secs(20);

/// Answers the few requests a server might send before `initialize` is answered.
struct Quiet;

impl Handler for Quiet {
    fn notification(&self, _: &str, _: Value) {}

    fn request(&self, _: &str, _: Value, responder: Responder) {
        responder.ok(Value::Null);
    }

    fn closed(&self) {}
}

/// Starts `program --lsp --stdio` and asks `initialize`; true if it answers with capabilities. TypeScript 6 and
/// older answer `--lsp` with an unknown-option error and end. `None` when it did not start or answer in time, which
/// says nothing about it.
pub(super) fn probe(supervisor: &Supervisor, env: &[(String, String)], program: &Path, root: &Path) -> Option<bool> {
    let mut command = std::process::Command::new(program);
    command
        .args(["--lsp", "--stdio"])
        .current_dir(root)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let spawned = match supervisor.spawn(command, Kind::LanguageServer, "tsc --lsp (probe)") {
        Ok(spawned) => spawned,
        Err(error) => {
            ide_core::diag::report("asking the project's TypeScript for its server", error);
            return None;
        }
    };
    let grace = Duration::from_millis(500);
    let (Some(stdin), Some(stdout)) = (spawned.stdin, spawned.stdout) else {
        supervisor.stop(spawned.id, grace);
        return None;
    };
    let connection = match Connection::start(stdout, stdin, std::sync::Arc::new(Quiet), "probe") {
        Ok(connection) => connection,
        Err(error) => {
            ide_core::diag::report("asking the project's TypeScript for its server", error);
            supervisor.stop(spawned.id, grace);
            return None;
        }
    };
    let params = json!({
        "processId": std::process::id(),
        "rootUri": crate::uri::from_path(root),
        "capabilities": {"general": {"positionEncodings": [Encoding::Utf16.kind()]}},
    });
    let answer = ask(&connection, "initialize", params, PROBE_TIMEOUT);
    let speaks = match answer {
        Ok(result) => Some(result.get("capabilities").is_some_and(Value::is_object)),
        Err(Error::Timeout) => None,
        Err(_) => Some(false),
    };
    if speaks == Some(true) {
        let _ = ask(&connection, "shutdown", Value::Null, grace);
        let _ = connection.notify("exit", Value::Null);
    }
    connection.end_input();
    supervisor.stop(spawned.id, grace);
    speaks
}

fn ask(connection: &Connection, method: &str, params: Value, timeout: Duration) -> Result<Value, Error> {
    let (tx, rx) = std::sync::mpsc::channel();
    connection.request(
        method,
        params,
        timeout,
        Box::new(move |answer| {
            let _ = tx.send(answer);
        }),
    )?;
    rx.recv().unwrap_or(Err(Error::ServerGone))
}
