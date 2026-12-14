//! git on the server of a remote workspace (E212, phase 16): the app hands a [`Server`] to [`Git::there`], and every
//! command of that git runs there in the folder the copy stands for, with paths of the copy turned into paths there
//! and back. The copy has no `.git`; what this crate read in a git folder directly is a script there
//! ([`crate::files`]). A local git refuses a folder of a copy, where the supervisor would start nothing anyway.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_core::Cancel;
use ide_process::tail::Tail;

use crate::error::{Error, Result};
use crate::run::{Call, Git, Output, STDERR_LIMIT, STDOUT_LIMIT};

/// A server that runs git for the copy of one folder.
pub trait Server: Send + Sync {
    /// What `path` of the copy is there; `None` outside the copy.
    fn there(&self, path: &Path) -> Option<PathBuf>;
    /// The path of the copy that stands for `path` there; `None` outside the folder there.
    fn here(&self, path: &Path) -> Option<PathBuf>;
    /// Runs `job` there and waits for its end; a job past its limit or cancelled ends with its process group, as
    /// `io::ErrorKind::TimedOut` or `io::ErrorKind::Interrupted`.
    fn run(&self, job: &Job<'_>) -> io::Result<Ran>;
    /// A command may have changed the files there, so the copy follows (E210).
    fn changed(&self);
    /// The files there changed and the copy follows them before this returns, such as after a checkpoint was restored
    /// there and the editors read the copy next; without waiting where a server cannot.
    fn follow(&self) {
        self.changed();
    }
}

/// One program run there.
#[derive(Debug)]
pub struct Job<'a> {
    /// The folder it starts in, there.
    pub dir: &'a Path,
    /// `git` from the server's `PATH`, or `/bin/sh` for a script.
    pub program: &'a str,
    /// Its arguments, with paths as they are there.
    pub args: &'a [OsString],
    /// The variables it gets besides the server's own environment.
    pub env: &'a [(OsString, OsString)],
    /// What it reads on standard input.
    pub input: Option<&'a [u8]>,
    /// How long it may run; `None` for as long as it takes, which `cancel` can end.
    pub limit: Option<Duration>,
    /// Ends it when cancelled.
    pub cancel: Option<&'a Cancel>,
    /// Whether it may take minutes, such as a push, and so runs beside the short jobs (E208).
    pub long: bool,
    /// Whether git writes its trace2 events into a file there, which comes back as [`Ran::trace`].
    pub trace: bool,
    /// Whether the job may use this Mac's ssh agent, which the user chose for this one job (E212).
    pub forward_agent: bool,
}

/// What a job printed and how it ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ran {
    /// Its exit code.
    pub code: i32,
    /// Standard output.
    pub stdout: Vec<u8>,
    /// Standard error.
    pub stderr: Vec<u8>,
    /// The trace2 events, for a job with [`Job::trace`].
    pub trace: Option<Vec<u8>>,
}

/// Where git runs for a folder.
#[derive(Clone, Default)]
pub enum Where {
    /// On this Mac.
    #[default]
    Here,
    /// On the server of a remote workspace.
    There(Arc<dyn Server>),
    /// Nowhere yet: a remote workspace whose user has not let it run anything there (E209).
    Waits,
}

impl std::fmt::Debug for Where {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Where::Here => "Here",
            Where::There(_) => "There",
            Where::Waits => "Waits",
        })
    }
}

impl Where {
    /// Whether the folder is a remote workspace's, whether git may run there or not.
    pub fn is_remote(&self) -> bool {
        !matches!(self, Where::Here)
    }
}

/// git subcommands that change nothing in the working tree, after which the copy has nothing to follow.
const READING: [&str; 26] = [
    "status",
    "log",
    "diff",
    "show",
    "rev-parse",
    "rev-list",
    "for-each-ref",
    "cat-file",
    "ls-files",
    "ls-tree",
    "config",
    "blame",
    "merge-base",
    "hash-object",
    "symbolic-ref",
    "diff-tree",
    "diff-index",
    "describe",
    "name-rev",
    "check-ignore",
    "show-ref",
    "count-objects",
    "var",
    "remote",
    "fetch",
    "--version",
];

/// Whether `args` of a git command may change the files of the working tree: anything but a known reading command,
/// and `stash list`, `branch` and `worktree list` read too.
pub(crate) fn may_change(args: &[OsString]) -> bool {
    let mut words = args.iter().map(|arg| arg.to_string_lossy());
    let mut command = None;
    while let Some(word) = words.next() {
        if word == "-c" || word == "-C" {
            words.next();
        } else if word == "--version" || !word.starts_with('-') {
            command = Some(word);
            break;
        }
    }
    let Some(command) = command else { return false };
    if READING.contains(&command.as_ref()) {
        return false;
    }
    let next = words.find(|word| !word.starts_with('-'));
    match command.as_ref() {
        "stash" => !matches!(next.as_deref(), Some("list" | "show" | "create")),
        "worktree" => !matches!(next.as_deref(), Some("list")),
        "branch" | "tag" => false,
        _ => true,
    }
}

/// `arg` with a path of the copy in it turned into the path there: the whole argument, or the value of `--name=`.
pub(crate) fn mapped(server: &dyn Server, arg: &OsStr) -> OsString {
    let bytes = arg.as_bytes();
    if bytes.starts_with(b"/") {
        if let Some(there) = server.there(Path::new(arg)) {
            return there.into_os_string();
        }
        return arg.to_os_string();
    }
    if bytes.starts_with(b"--")
        && let Some(equals) = bytes.iter().position(|byte| *byte == b'=')
        && bytes.get(equals + 1) == Some(&b'/')
    {
        let value = Path::new(OsStr::from_bytes(&bytes[equals + 1..]));
        if let Some(there) = server.there(value) {
            let mut out = OsString::from(OsStr::from_bytes(&bytes[..=equals]));
            out.push(there.as_os_str());
            return out;
        }
    }
    arg.to_os_string()
}

/// `path` as it is there for a file this crate reads or writes: one of the copy turned into the path there, any other
/// taken as a path there already, such as a git folder outside the folder there.
pub(crate) fn there_or_as_is(server: &dyn Server, path: &Path) -> PathBuf {
    server.there(path).unwrap_or_else(|| path.to_path_buf())
}

impl Git {
    /// Runs `call` on `server` in the folder there its folder of the copy stands for; the copy follows a command that
    /// may have changed files there.
    pub(crate) fn run_there(&self, server: &Arc<dyn Server>, call: Call<'_>) -> Result<Output> {
        let deadline = self.deadline();
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err(Error::TimedOut);
        }
        let dir = server.there(call.dir).ok_or_else(|| Error::NotARepository {
            path: call.dir.to_path_buf(),
        })?;
        let args: Vec<OsString> = call.args.iter().map(|arg| mapped(server.as_ref(), arg)).collect();
        let mut env = crate::run::prepared(Vec::new());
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
        let command = crate::run::label(Path::new("git"), &args);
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

#[cfg(test)]
mod tests {
    use super::*;

    struct Map;

    impl Server for Map {
        fn there(&self, path: &Path) -> Option<PathBuf> {
            ide_core::path_map::PathMap::new("/copy/p", "/srv/p").to_there(path)
        }
        fn here(&self, path: &Path) -> Option<PathBuf> {
            ide_core::path_map::PathMap::new("/copy/p", "/srv/p").to_here(path)
        }
        fn run(&self, _job: &Job<'_>) -> io::Result<Ran> {
            Ok(Ran::default())
        }
        fn changed(&self) {}
    }

    fn args(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    #[test]
    fn paths_of_the_copy_in_arguments_become_paths_there() {
        let map = |arg: &str| mapped(&Map, OsStr::new(arg)).to_string_lossy().into_owned();
        assert_eq!(map("/copy/p/src/a.rs"), "/srv/p/src/a.rs");
        assert_eq!(map("--git-dir=/copy/p/.git"), "--git-dir=/srv/p/.git");
        assert_eq!(map("/dev/null"), "/dev/null");
        assert_eq!(map("src/a.rs"), "src/a.rs");
        assert_eq!(map("HEAD:src/a.rs"), "HEAD:src/a.rs");
        assert_eq!(
            there_or_as_is(&Map, Path::new("/elsewhere/.git")),
            PathBuf::from("/elsewhere/.git")
        );
    }

    #[test]
    fn reading_commands_leave_the_copy_alone() {
        assert!(!may_change(&args(&["-c", "core.quotepath=false", "status", "-z"])));
        assert!(!may_change(&args(&["stash", "list", "-z"])));
        assert!(!may_change(&args(&["--version"])));
        assert!(may_change(&args(&["commit", "-m", "x"])));
        assert!(may_change(&args(&["stash", "push"])));
        assert!(may_change(&args(&["-c", "x=y", "checkout", "main"])));
        assert!(may_change(&args(&["apply", "--cached"])), "a hook may run with it");
    }
}
