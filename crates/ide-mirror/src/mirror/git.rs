//! Git on the server (E212): the [`ide_git::Server`] of a copy runs each git command as a job on the framed shells, in
//! the folder there that a folder of the copy stands for, and has the copy follow a command that may change files.
//! Nothing runs before the user let the workspace run programs there (E209).

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_git::{Job, Ran, Server};

use super::{Inner, Mirror, Trigger};
use crate::Transport;
use crate::channel::Channel;
use crate::scripts::quote;

/// How long a job without a limit may run at most; the user's cancel ends it before.
const UNLIMITED: Duration = Duration::from_secs(24 * 60 * 60);

impl Mirror {
    /// The server that runs git for this copy.
    pub fn git_server(&self) -> Arc<dyn Server> {
        Arc::new(There { mirror: self.clone() })
    }
}

struct There {
    mirror: Mirror,
}

impl Server for There {
    fn there(&self, path: &Path) -> Option<PathBuf> {
        self.mirror.there(path)
    }

    fn here(&self, path: &Path) -> Option<PathBuf> {
        self.mirror.here(path)
    }

    fn run(&self, job: &Job<'_>) -> io::Result<Ran> {
        let inner = &self.mirror.inner;
        inner.ready()?;
        if inner.control.lock_ignoring_poison().runs_there != Some(true) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the user has not let this workspace run programs on its server",
            ));
        }
        let marker = format!("\x1e{} trace", ide_remote::askpass::token());
        let script = script(job, &marker)?;
        let limit = job.limit.unwrap_or(UNLIMITED);
        let out = if job.forward_agent {
            inner.with_agent(&script, job, limit)?
        } else if job.long {
            inner
                .long
                .run_until(&script, job.input, limit, &inner.short, job.cancel)?
        } else {
            inner
                .short
                .run_until(&script, job.input, limit, &inner.long, job.cancel)?
        };
        let (stderr, trace) = split_trace(out.stderr, &marker, job.trace);
        Ok(Ran {
            code: out.code,
            stdout: out.stdout,
            stderr,
            trace,
        })
    }

    fn changed(&self) {
        self.mirror.sync(Trigger::Git);
    }

    fn follow(&self) {
        self.mirror.sync_now(Trigger::Git);
    }
}

impl Inner {
    /// Runs `script` on a shell of its own that forwards this Mac's ssh agent, which closes after it.
    fn with_agent(&self, script: &str, job: &Job<'_>, limit: Duration) -> io::Result<crate::channel::Output> {
        if self.transport.agent_shell().is_none() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "this connection cannot forward the ssh agent",
            ));
        }
        let channel = Channel::new("agent", Arc::new(Agent(self.transport.clone())));
        if let Some(path) = self.short.kept_path() {
            channel.keep_path(&path);
        }
        let out = channel.run_until(script, job.input, limit, &self.long, job.cancel);
        channel.close();
        out
    }
}

/// The transport whose shell forwards the agent.
struct Agent(Arc<dyn Transport>);

impl Transport for Agent {
    fn shell(&self) -> Command {
        self.0.agent_shell().unwrap_or_else(|| self.0.shell())
    }

    fn host(&self, limit: Duration) -> io::Result<String> {
        self.0.host(limit)
    }

    fn label(&self) -> String {
        format!("{} with the ssh agent", self.0.label())
    }
}

/// The script of `job`: into its folder, its variables, then its program, whose trace2 events follow its standard
/// error after `marker` where the job wants them.
fn script(job: &Job<'_>, marker: &str) -> io::Result<String> {
    let mut script = format!("cd {} || exit 125\n", quote(&job.dir.to_string_lossy()));
    for (name, value) in job.env {
        let name = name.to_string_lossy();
        let valid = name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !valid {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("no variable name: {name}"),
            ));
        }
        script.push_str(&format!("{name}={};export {name}\n", quote(&value.to_string_lossy())));
    }
    let mut command = quote(job.program);
    for arg in job.args {
        command.push(' ');
        command.push_str(&quote(&lossless(arg)?));
    }
    if job.input.is_some() {
        command.push_str(" <\"$D/i\"");
    }
    if job.trace {
        script.push_str("GIT_TRACE2_EVENT=\"$D/t\";export GIT_TRACE2_EVENT\n");
        script.push_str(&format!(
            "{command}\nc=$?\nprintf '\\n%s\\n' {} >&2\ncat \"$D/t\" >&2 2>/dev/null\nrm -f \"$D/t\"\nexit $c\n",
            quote(marker)
        ));
    } else {
        script.push_str(&format!("exec {command}\n"));
    }
    Ok(script)
}

/// `arg` as text; a name git takes as bytes this Mac cannot spell in a script is refused rather than changed.
fn lossless(arg: &OsString) -> io::Result<String> {
    arg.to_str()
        .map(str::to_string)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "an argument that is no UTF-8"))
}

/// Standard error and, for a job that wanted it, the trace after the last `marker`.
fn split_trace(stderr: Vec<u8>, marker: &str, traced: bool) -> (Vec<u8>, Option<Vec<u8>>) {
    if !traced {
        return (stderr, None);
    }
    let needle = format!("\n{marker}\n");
    let found = stderr
        .windows(needle.len())
        .rposition(|window| window == needle.as_bytes());
    match found {
        Some(at) => {
            let trace = stderr[at + needle.len()..].to_vec();
            (stderr[..at].to_vec(), Some(trace))
        }
        None => (stderr, Some(Vec::new())),
    }
}

#[cfg(test)]
#[path = "git_tests.rs"]
mod tests;
