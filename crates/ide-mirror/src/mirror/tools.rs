//! Tools on the server (E216, stage 6): a program a remote workspace starts for its tests, its containers or its
//! dev servers runs there, in the folder there that a folder of the copy stands for, with its output streaming back
//! while it runs; nothing of the project ever starts on this Mac. Each run is a session of its own on the master, as
//! a test run or `docker events` would hold a framed shell for minutes. It runs in a process group of its own, which
//! ends as soon as the session's standard input closes, so stopping the local ssh ends the program there too.
//! A port there reaches this Mac only through the master's forward on 127.0.0.1.

use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{ChildStderr, ChildStdin, ChildStdout, Stdio};

use ide_core::LockIgnoringPoison;
use ide_process::{Kind, ProcessId, Supervisor};

use super::Mirror;
use crate::scripts::quote;

/// A program to start there.
#[derive(Debug, Clone, Default)]
pub struct Start {
    /// The folder of the copy it runs in; it runs in the folder there that this one stands for.
    pub dir: PathBuf,
    /// The program, by its name in the `PATH` there or by its path there.
    pub program: String,
    /// Its arguments, passed as they are.
    pub args: Vec<String>,
    /// Variables it gets beside the environment of a shell there; nothing of this Mac's environment goes along.
    pub env: Vec<(String, String)>,
    /// A folder there for the run's own files, made for it and removed after it, from [`Mirror::scratch_there`].
    pub scratch: Option<String>,
    /// Files to write before the program starts, by their path there, each in `scratch`.
    pub files: Vec<(String, String)>,
    /// A file there whose growth comes back on standard error while the program runs, such as a test tool's results.
    pub follow: Option<String>,
    /// Whether the program reads the session's standard input; then the program, not the end of that input, decides
    /// when it ends, and stopping the local ssh still ends it.
    pub input: bool,
}

/// A program that runs there.
pub struct Started {
    /// The local ssh that carries it, through the supervisor.
    pub id: ProcessId,
    /// What the program prints, both its standard output and its error.
    pub stdout: ChildStdout,
    /// The growth of the followed file, then what goes wrong before the program starts.
    pub stderr: ChildStderr,
    /// The session's input: the program's own with [`Start::input`], else the line whose end ends the program.
    pub stdin: ChildStdin,
}

impl Mirror {
    /// The folder there a folder or file of the copy stands for; `None` outside the copy or before the connection
    /// said where the folder there is.
    pub fn there(&self, path: &Path) -> Option<PathBuf> {
        let inner = &self.inner;
        let folder = inner.manifest.lock_ignoring_poison().identity.as_ref()?.folder.clone();
        let canonical = inner.root.canonicalize().ok();
        let rest = path
            .strip_prefix(&inner.root)
            .ok()
            .or_else(|| path.strip_prefix(canonical.as_deref()?).ok())?;
        if rest
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return None;
        }
        if rest.as_os_str().is_empty() {
            return Some(PathBuf::from(folder));
        }
        Some(Path::new(&folder).join(rest))
    }

    /// The path in the copy that a path there stands for; `None` outside the folder there.
    pub fn here(&self, path: &Path) -> Option<PathBuf> {
        let inner = &self.inner;
        let folder = inner.manifest.lock_ignoring_poison().identity.as_ref()?.folder.clone();
        let rest = path.strip_prefix(&folder).ok()?;
        if rest
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return None;
        }
        Some(inner.root.join(rest))
    }

    /// A folder there that no run used yet, for [`Start::scratch`]; the run makes it with rights for its user only.
    pub fn scratch_there(&self) -> String {
        fresh_scratch()
    }

    /// The folder from [`Mirror::scratch_there`] that `path` there lies in.
    pub fn scratch_of(path: &str) -> Option<String> {
        let rest = path.strip_prefix(SCRATCH)?;
        let token = rest
            .split('/')
            .next()
            .filter(|token| !token.is_empty() && token.chars().all(|c| c.is_ascii_alphanumeric()))?;
        Some(format!("{SCRATCH}{token}"))
    }

    /// Starts `start` there as `kind`, named `label` in the activity view, once the user let the workspace run programs
    /// there (E209).
    pub fn start_there(&self, start: &Start, kind: Kind, label: &str) -> io::Result<Started> {
        let inner = &self.inner;
        inner.ready()?;
        if inner.control.lock_ignoring_poison().runs_there != Some(true) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the user has not let this workspace run programs on its server",
            ));
        }
        let dir = self
            .there(&start.dir)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the folder is not in the workspace's copy"))?;
        let script = script(start, &dir.to_string_lossy(), inner.short.kept_path().as_deref())?;
        let mut command = inner.transport.shell();
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let spawned = Supervisor::global().spawn(command, kind, label)?;
        let (Some(mut stdin), Some(stdout), Some(stderr)) = (spawned.stdin, spawned.stdout, spawned.stderr) else {
            Supervisor::global().stop(spawned.id, std::time::Duration::ZERO);
            return Err(io::Error::other("the shell there has no pipes"));
        };
        let line = format!("exec /bin/sh -c {}\n", quote(&script));
        if let Err(error) = io::Write::write_all(&mut stdin, line.as_bytes()) {
            Supervisor::global().stop(spawned.id, std::time::Duration::ZERO);
            return Err(error);
        }
        Ok(Started {
            id: spawned.id,
            stdout,
            stderr,
            stdin,
        })
    }

    /// Has a free port of this Mac's loopback reach the port `there` of the loopback there (E216): the same number
    /// where it is free here, else one the system picks. Only 127.0.0.1 listens, so no other machine reaches it.
    pub fn forward_port(&self, there: u16) -> io::Result<u16> {
        if self.inner.control.lock_ignoring_poison().runs_there != Some(true) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the user has not let this workspace run programs on its server",
            ));
        }
        let local = free_port(there)?;
        self.inner.transport.forward_port(local, there, false)?;
        Ok(local)
    }

    /// Stops forwarding the port `local` of this Mac to `there`.
    pub fn unforward_port(&self, local: u16, there: u16) -> io::Result<()> {
        self.inner.transport.forward_port(local, there, true)
    }
}

/// The start of the path of every run's own folder there.
const SCRATCH: &str = "/tmp/ide-run-";

fn fresh_scratch() -> String {
    format!("{SCRATCH}{}", ide_remote::askpass::token())
}

/// `wanted` where this Mac's loopback has it free, else a port the system picks.
fn free_port(wanted: u16) -> io::Result<u16> {
    if wanted >= 1024
        && let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, wanted))
    {
        drop(listener);
        return Ok(wanted);
    }
    Ok(TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr()?.port())
}

/// Whether `name` may stand in a script as a variable's name.
fn variable(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The script of a run in `dir` there with `path` as its `PATH`. The program runs in a group of its own whose leader
/// is no child of the script, so `kill -0` sees its end; a watcher on the session's input ends the group once that
/// input closes, and the followed file comes back on standard error in whole steps of what was written.
fn script(start: &Start, dir: &str, path: Option<&str>) -> io::Result<String> {
    let scratch = start.scratch.clone().unwrap_or_else(fresh_scratch);
    let mut script = String::new();
    if let Some(path) = path {
        script.push_str(&format!("PATH={};export PATH\n", quote(path)));
    }
    script.push_str(&format!(
        "S={};mkdir -m 700 \"$S\"||exit 125;trap 'rm -rf \"$S\"' EXIT\n",
        quote(&scratch)
    ));
    for (file, content) in &start.files {
        let inside = Path::new(file).strip_prefix(&scratch).is_ok_and(|rest| {
            rest.components()
                .all(|part| matches!(part, std::path::Component::Normal(_)))
        });
        if !inside {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("a file outside the run's folder: {file}"),
            ));
        }
        script.push_str(&format!(
            "mkdir -p \"$(dirname {f})\";printf %s {c} >{f}\n",
            f = quote(file),
            c = quote(content)
        ));
    }
    script.push_str(&format!("cd {}||exit 125\n", quote(dir)));
    for (name, value) in &start.env {
        if !variable(name) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("no variable name: {name}"),
            ));
        }
        script.push_str(&format!("{name}={};export {name}\n", quote(value)));
    }
    let mut command = quote(&start.program);
    for arg in &start.args {
        command.push(' ');
        command.push_str(&quote(arg));
    }
    let input = if start.input { "<&3" } else { "</dev/null" };
    let follow = start.follow.as_deref().map(quote).unwrap_or_default();
    script.push_str(&format!(
        "exec 3<&0 0</dev/null\n\
         if command -v setsid >/dev/null 2>&1;then G=s;elif command -v perl >/dev/null 2>&1;then G=p;else G=n;fi\n\
         R='\"$@\" 2>&1;echo $? >\"$0\"'\n\
         (case $G in\n\
         s) setsid /bin/sh -c \"$R\" \"$S/c\" {command} {input} & ;;\n\
         p) perl -e 'setpgrp(0,0);exec @ARGV' /bin/sh -c \"$R\" \"$S/c\" {command} {input} & ;;\n\
         *) /bin/sh -c \"$R\" \"$S/c\" {command} {input} & ;;\n\
         esac;echo $! >\"$S/p\")\n\
         P=$(cat \"$S/p\")\n\
         k(){{ if [ $G = n ];then kill -$1 $P;else kill -$1 -$P;fi 2>/dev/null; }}\n\
         W=\n\
         if [ {watch} = 1 ];then (while IFS= read -r _;do :;done;k TERM;sleep 1;k KILL) <&3 >/dev/null 2>&1 & W=$!;fi\n\
         F={follow};n=0\n\
         e(){{ [ -n \"$F\" ]&&[ -f \"$F\" ]||return 0;s=$(($(wc -c <\"$F\")));[ $s -gt $n ]||return 0;\
         tail -c +$((n+1)) \"$F\"|head -c $((s-n)) >&2;n=$s; }}\n\
         while kill -0 $P 2>/dev/null;do e;sleep 0.2;done\n\
         e\n\
         [ -n \"$W\" ]&&{{ kill $W;wait $W; }} 2>/dev/null\n\
         [ -s \"$S/c\" ]&&exit $(cat \"$S/c\")\n\
         exit 143\n",
        watch = if start.input { 0 } else { 1 },
    ));
    Ok(script)
}

#[cfg(test)]
#[path = "tools_tests.rs"]
mod tests;
