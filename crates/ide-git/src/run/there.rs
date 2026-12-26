//! A call of a git that runs on a remote workspace's server (E212).

use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use ide_process::tail::Tail;

use super::{Call, Git, Output, STDERR_LIMIT, STDOUT_LIMIT, label, prepared};
use crate::error::{Error, Result};
use crate::on_server::{Job, Server, mapped, may_change};

impl Git {
    /// Runs `call` on `server` in the folder there its folder of the copy stands for; the copy follows a command that
    /// may have changed files there.
    pub(super) fn run_there(&self, server: &Arc<dyn Server>, call: Call<'_>) -> Result<Output> {
        let deadline = self.deadline();
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err(Error::TimedOut);
        }
        let dir = server.there(call.dir).ok_or_else(|| Error::NotARepository {
            path: call.dir.to_path_buf(),
        })?;
        let there = |arg: &OsString| match call.texts.contains(arg) {
            true => arg.clone(),
            false => mapped(server.as_ref(), arg),
        };
        let args: Vec<OsString> = call.args.iter().map(there).collect();
        let mut env = prepared(Vec::new());
        env.extend(
            call.env
                .iter()
                .map(|(name, value)| (name.clone(), mapped(server.as_ref(), value))),
        );
        let left = deadline.map(|deadline| deadline.saturating_duration_since(Instant::now()));
        let limit = match (call.timeout, left) {
            (Some(own), Some(left)) => Some(own.min(left)),
            (own, left) => own.or(left),
        };
        let command = label(Path::new("git"), &args);
        let job = Job {
            dir: &dir,
            program: "git",
            args: &args,
            env: &env,
            input: call.input.as_deref(),
            limit,
            cancel: call.cancel,
            long: call.timeout.is_none(),
            trace: call.trace,
            forward_agent: self.forwards_agent(),
        };
        let ran = server.run(&job).map_err(|error| match error.kind() {
            io::ErrorKind::TimedOut => Error::TimedOut,
            io::ErrorKind::Interrupted => Error::Cancelled,
            _ => Error::Io(error),
        });
        if may_change(&args) {
            server.changed();
        }
        let ran = ran?;
        let mut tail = Tail::new(STDERR_LIMIT);
        tail.push(&ran.stderr);
        if let Some(progress) = call.progress {
            for line in String::from_utf8_lossy(&ran.stderr).split(['\n', '\r']) {
                if !line.is_empty() {
                    progress(line);
                }
            }
        }
        if ran.stdout.len() > STDOUT_LIMIT {
            return Err(Error::OutputTooLarge);
        }
        Ok(Output {
            code: ran.code,
            stdout: ran.stdout,
            stderr_truncated: tail.dropped() > 0,
            stderr: tail.text(),
            command,
            dir: call.dir.to_path_buf(),
            trace: ran.trace,
        })
    }
}
