//! One git process per call, through the supervisor, with the user's environment, limits on what it may print, and an
//! end that can be waited for, cancelled or timed out.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use ide_core::LockIgnoringPoison;
use ide_core::git_files::Found;
use ide_process::pipes::{Pipes, Stream};
use ide_process::tool;
use ide_process::{Ending, Kind, ProcessId, Spawned, Supervisor};

use crate::error::{Error, Result};
use crate::git_output::Said;
use crate::on_server::{Server, Where};
use crate::repo::Anchor;
use crate::untrusted::{self, Policy, UserConfig};

/// How much of standard error is kept.
pub(crate) const STDERR_LIMIT: usize = 64 * 1024;

/// How much of standard output is read before the call fails; diffs and patches are useless when cut.
pub(crate) const STDOUT_LIMIT: usize = 256 * 1024 * 1024;

/// The limit for commands that only read or write the local repository.
pub(crate) const LOCAL_TIMEOUT: Duration = Duration::from_secs(300);

/// How long a stopped git gets for each step from SIGTERM to SIGKILL.
const STOP_GRACE: Duration = Duration::from_millis(500);

/// SIGHUP, SIGINT, SIGKILL and SIGTERM: someone stopped git, it did not crash.
const STOP_SIGNALS: [i32; 4] = [1, 2, 9, 15];

/// How often a call that can be cancelled looks whether it was; nothing wakes it when that happens.
const CANCEL_LOOK: Duration = Duration::from_millis(50);

/// How long a call that was stopped waits at a time for its process to end, which SIGKILL guarantees.
const STOPPED_LOOK: Duration = Duration::from_secs(60);

/// How often a call whose pipes are still open looks whether its process ended.
const END_LOOK: Duration = Duration::from_millis(250);

/// How long the pipes of a git that ended may stay open before they are given up: a grandchild outside its process
/// group, such as an ssh ControlPersist master, can hold them for as long as it lives.
const AFTERMATH: Duration = Duration::from_secs(2);

/// Variables that tie git to one repository; `git rev-parse --local-env-vars` lists them.
const REPOSITORY_VARIABLES: [&str; 15] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_OBJECT_DIRECTORY",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_GRAFT_FILE",
    "GIT_INDEX_FILE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_REPLACE_REF_BASE",
    "GIT_PREFIX",
    "GIT_SHALLOW_FILE",
    "GIT_COMMON_DIR",
];

/// Variables this crate sets itself.
const OWN_VARIABLES: [&str; 10] = [
    "GIT_TERMINAL_PROMPT",
    "GIT_TRACE2_PARENT_SID",
    "GIT_TRACE2_PARENT_NAME",
    "GIT_EDITOR",
    "GIT_MERGE_AUTOEDIT",
    "GIT_TRACE2_EVENT",
    "LC_ALL",
    "LANG",
    "LANGUAGE",
    "GIT_PAGER",
];

pub use ide_core::Cancel;

/// The app's way of running git: the program from the login shell's PATH, that shell's environment, and the
/// supervisor every process goes through. Make one and clone it: clones share what it found.
#[derive(Clone)]
pub struct Git {
    inner: Arc<Inner>,
}

#[derive(Clone)]
struct Inner {
    program: Option<PathBuf>,
    environment: Vec<(OsString, OsString)>,
    supervisor: Supervisor,
    /// `-c` settings before every git command.
    settings: Vec<&'static str>,
    /// When every call of this git fails with `Error::TimedOut`, whatever its own limit.
    deadline: Option<Instant>,
    /// The repository an unattended git finds repositories through, never through a worktree's `.git` file.
    anchor: Option<Anchor>,
    /// The submodules each index records, by git folder, while the index is unchanged.
    gitlinks: Arc<Mutex<Gitlinks>>,
    /// The server every command runs on, for a remote workspace (E212).
    server: Option<Arc<dyn Server>>,
    /// Whether a command there may use this Mac's ssh agent, as the user chose for it.
    forward_agent: bool,
    /// The variables of the askpass helper the commands that reach a remote ask the user through (E362).
    askpass: Vec<(OsString, OsString)>,
}

/// The submodules each index records, as of its stamp, by git folder.
type Gitlinks = HashMap<PathBuf, (IndexStamp, Vec<PathBuf>)>;

/// When an index last changed and how large it is, `None` when there is none.
type IndexStamp = Option<(SystemTime, u64)>;

/// The most indexes whose submodules are remembered.
const GITLINKS_KEPT: usize = 64;

/// The settings of git for the orchestrator (E192): no hooks, since a builder could plant them or point
/// `core.hooksPath` at its worktree; no fsmonitor, which runs a program the repository names; no credential helper;
/// no remote at all, as the one push runs with the user's git; no signing program; no editor; and no automatic
/// maintenance, which would leave a detached git behind. `/dev/null` is an empty folder nothing can be written into.
const UNATTENDED: [&str; 11] = [
    "core.hooksPath=/dev/null",
    "core.fsmonitor=false",
    "credential.helper=",
    "protocol.allow=never",
    "commit.gpgSign=false",
    "tag.gpgSign=false",
    "log.showSignature=false",
    "core.editor=true",
    "sequence.editor=true",
    "gc.auto=0",
    "maintenance.auto=false",
];

impl std::fmt::Debug for Git {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Git")
            .field("program", &self.inner.program)
            .finish_non_exhaustive()
    }
}

impl Git {
    /// git with the login shell's `environment`, which carries PATH, `SSH_AUTH_SOCK` and what credential helpers need.
    pub fn new(supervisor: &Supervisor, environment: Vec<(String, String)>) -> Git {
        let path = tool::var(&environment, "PATH").map(str::to_string);
        let environment = prepared(environment);
        let program = tool::which("git", path.as_deref()).or_else(|| {
            let fallback = PathBuf::from("/usr/bin/git");
            fallback.exists().then_some(fallback)
        });
        Git {
            inner: Arc::new(Inner {
                program,
                environment,
                supervisor: supervisor.clone(),
                settings: Vec::new(),
                deadline: None,
                anchor: None,
                gitlinks: Arc::default(),
                server: None,
                forward_agent: false,
                askpass: Vec::new(),
            }),
        }
    }

    /// The same git running every command on `server`, in the folder there that a path of the copy stands for (E212).
    pub fn there(&self, server: Arc<dyn Server>) -> Git {
        let mut inner = Inner::clone(&self.inner);
        inner.server = Some(server);
        inner.anchor = None;
        inner.gitlinks = Arc::default();
        Git { inner: Arc::new(inner) }
    }

    /// The git for a folder at `place`: this one, the same running on the server, or none while the user has not let
    /// the workspace run anything there (E209).
    pub fn at(&self, place: &Where) -> Option<Git> {
        match place {
            Where::Here => Some(self.clone()),
            Where::There(server) => Some(self.there(server.clone())),
            Where::Waits => None,
        }
    }

    /// Whether this git runs on a server, from [`Git::there`].
    pub fn is_there(&self) -> bool {
        self.inner.server.is_some()
    }

    pub(crate) fn server(&self) -> Option<&Arc<dyn Server>> {
        self.inner.server.as_ref()
    }

    /// The same git whose commands there may use this Mac's ssh agent, which the user chose for one push (E212).
    pub fn forwarding_agent(&self) -> Git {
        let mut inner = Inner::clone(&self.inner);
        inner.forward_agent = true;
        Git { inner: Arc::new(inner) }
    }

    pub(crate) fn forwards_agent(&self) -> bool {
        self.inner.forward_agent
    }

    /// The same git whose fetch, pull and push ask the user for a password or passphrase through the askpass helper
    /// `environment` names, such as `ide_remote::askpass::git_environment` gives, for one operation the user started
    /// (E362). A git there never gets them, as this Mac's credentials stay on it.
    pub fn asking(&self, environment: Vec<(String, String)>) -> Git {
        let mut inner = Inner::clone(&self.inner);
        inner.askpass = environment
            .into_iter()
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .collect();
        Git { inner: Arc::new(inner) }
    }

    /// The askpass variables of [`Git::asking`] for a command that reaches a remote; none for a git there.
    pub(crate) fn askpass(&self) -> &[(OsString, OsString)] {
        if self.is_there() { &[] } else { &self.inner.askpass }
    }

    /// Where the files this crate reads itself are: on this Mac, or on the server.
    pub(crate) fn files(&self) -> crate::files::Files<'_> {
        match &self.inner.server {
            Some(server) => crate::files::Files::There(server),
            None => crate::files::Files::Here,
        }
    }

    /// The same git for the orchestrator of work orders (E192): every command runs without the repository's hooks,
    /// fsmonitor, credential helpers, remotes and signing, with `environment` instead of the login shell's, such as
    /// `ide_process::order_env::for_orders` gives, and fails with `Error::TimedOut` once `deadline` passed. The git the
    /// user's own commits go through keeps its hooks.
    ///
    /// Each repository it finds runs every command with that repository's git folder and working tree named
    /// explicitly, so a `.git` file changed afterwards points it nowhere else; [`Git::bound_to`] also keeps the
    /// finding itself away from a worktree's `.git` file.
    pub fn unattended(&self, environment: Vec<(String, String)>, deadline: Instant) -> Git {
        Git {
            inner: Arc::new(Inner {
                program: self.inner.program.clone(),
                environment: prepared(environment),
                supervisor: self.inner.supervisor.clone(),
                settings: UNATTENDED.to_vec(),
                deadline: Some(deadline),
                anchor: self.inner.anchor.clone(),
                gitlinks: self.inner.gitlinks.clone(),
                server: self.inner.server.clone(),
                forward_agent: false,
                askpass: Vec::new(),
            }),
        }
    }

    /// The same git bound to the user's working copy `root` lies in (E192): an unattended git then finds that copy and
    /// the worktrees of its repository only through the records in its git folder, never through a worktree's `.git`
    /// file, which a builder or a gate could point at a configuration of its own; other folders are no repository.
    pub fn bound_to(&self, root: &Path) -> Git {
        self.anchored(Anchor::at(root))
    }

    pub(crate) fn anchored(&self, anchor: Anchor) -> Git {
        let mut inner = Inner::clone(&self.inner);
        inner.anchor = Some(anchor);
        Git { inner: Arc::new(inner) }
    }

    /// What this git finds repositories through, from [`Git::bound_to`] or the repository it belongs to.
    pub(crate) fn anchor(&self) -> Option<&Anchor> {
        self.inner.anchor.as_ref()
    }

    /// Whether this git on this Mac leaves `dir` alone: a folder of a remote workspace's copy, whose git runs on its
    /// server (E212) and where the supervisor would start nothing anyway (E215).
    pub(crate) fn refuses_here(&self, dir: &Path) -> bool {
        !self.is_there() && self.inner.supervisor.is_fenced(dir)
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.inner.deadline
    }

    /// Whether this git runs without hooks, from [`Git::unattended`].
    pub fn is_unattended(&self) -> bool {
        !self.inner.settings.is_empty()
    }

    /// The git program in use, if one was found; `git` on the server's `PATH` for a git there.
    pub fn program(&self) -> Option<&Path> {
        if self.is_there() {
            return Some(Path::new("git"));
        }
        self.inner.program.as_deref()
    }

    /// git's version, such as `git version 2.50.1`; `GitMissing` when git cannot run.
    pub fn version(&self) -> Result<String> {
        let dir = std::env::temp_dir();
        let output = self.ok(Call::new(&dir, ["--version"], Policy::Untrusted))?;
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    /// The program called `name` on the login shell's PATH.
    #[cfg(feature = "secrets")]
    pub(crate) fn find(&self, name: &str) -> Option<PathBuf> {
        let path = self.inner.environment.iter().find(|(name, _)| name == "PATH");
        tool::which(name, path.and_then(|(_, path)| path.to_str()))
    }

    /// Runs `call` and fails unless git exits with 0.
    pub(crate) fn ok(&self, call: Call<'_>) -> Result<Output> {
        let output = self.run(call)?;
        if output.code == 0 {
            Ok(output)
        } else {
            Err(failure(&output))
        }
    }

    /// Runs `call` to its end; the exit code is the caller's to judge.
    pub(crate) fn run(&self, mut call: Call<'_>) -> Result<Output> {
        if let Some(server) = &self.inner.server {
            if call.policy == Policy::Untrusted {
                let neutral = crate::untrusted::on_server::environment(server, call.dir)?;
                call.env.extend(neutral);
            }
            return self.run_there(server, call);
        }
        let program = self.inner.program.as_ref().ok_or(Error::GitMissing)?;
        if !self.inner.settings.is_empty() {
            let mut args: Vec<OsString> = self
                .inner
                .settings
                .iter()
                .flat_map(|setting| [OsString::from("-c"), OsString::from(setting)])
                .collect();
            args.append(&mut call.args);
            call.args = args;
        }
        if call.policy == Policy::Untrusted {
            let neutral = untrusted::environment(call.dir, &self.inner.environment, |at| self.users(at), &|found| {
                self.gitlinks(found)
            })?;
            call.env.extend(neutral);
        }
        self.run_program(program, call)
    }

    /// The user's system and global configuration as git reads it in `dir`, where conditional includes may apply.
    fn users(&self, dir: &Path) -> UserConfig {
        let read = |scope: &str| {
            let call = Call::new(dir, ["config", "--includes", "-z", "--list", scope], Policy::Trusted)
                .envs(&untrusted::fixed_environment());
            self.run(call)
                .ok()
                .filter(|output| output.code == 0)
                .map(|output| output.stdout)
        };
        UserConfig::parse(&[read("--system"), read("--global")])
    }

    /// The submodules the index of `found` records, as paths below its working tree; git's own reading of the index
    /// with the settings that hold whatever the repository configures, as `ls-files` runs nothing else.
    fn gitlinks(&self, found: &Found) -> Result<Vec<PathBuf>> {
        let stamp = std::fs::metadata(found.git_dir.join("index"))
            .ok()
            .and_then(|meta| Some((meta.modified().ok()?, meta.len())));
        if let Some((known, links)) = self.inner.gitlinks.lock_ignoring_poison().get(&found.git_dir)
            && *known == stamp
            && stamp.is_some()
        {
            return Ok(links.clone());
        }
        let call = Call::new(&found.root, ["ls-files", "--stage", "-z"], Policy::Trusted)
            .envs(&untrusted::fixed_environment());
        let output = self.run(call)?;
        if output.code != 0 {
            return Err(Error::UncheckedConfig {
                path: found.git_dir.join("index"),
                why: "an index git cannot list, so its submodules cannot be checked",
            });
        }
        let links = untrusted::gitlinks(&output.stdout);
        let mut known = self.inner.gitlinks.lock_ignoring_poison();
        if known.len() >= GITLINKS_KEPT {
            known.clear();
        }
        known.insert(found.git_dir.clone(), (stamp, links.clone()));
        Ok(links)
    }

    /// Runs another program the same way, such as gitleaks.
    pub(crate) fn run_program(&self, program: &Path, call: Call<'_>) -> Result<Output> {
        if self.inner.deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err(Error::TimedOut);
        }
        let mut command = Command::new(program);
        command
            .args(&call.args)
            .current_dir(call.dir)
            .env_clear()
            .envs(self.inner.environment.iter().map(|(k, v)| (k, v)))
            .envs(call.env.iter().map(|(k, v)| (k, v)))
            .stdin(if call.input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let kind = if program.file_name() == Some(OsStr::new("git")) {
            Kind::Git
        } else {
            Kind::Tool
        };
        let label = label(program, &call.args);
        let spawned = match self.inner.supervisor.spawn_awaited(command, kind, label.clone()) {
            Ok(spawned) => spawned,
            Err(error) if error.kind() == io::ErrorKind::NotFound && !program.exists() => {
                return Err(Error::GitMissing);
            }
            Err(error) => return Err(Error::Io(error)),
        };
        self.collect(spawned, call, label)
    }

    fn collect(&self, spawned: Spawned, mut call: Call<'_>, command: String) -> Result<Output> {
        let id = spawned.id;
        let supervisor = &self.inner.supervisor;
        let pipes = Pipes::new(spawned.stdin, call.input.take(), spawned.stdout, spawned.stderr);
        let (mut stdout, mut stderr) = (Limited::new(STDOUT_LIMIT), Errors::new(STDERR_LIMIT));
        let served = pipes.and_then(|mut pipes| self.serve(id, &mut pipes, &mut call, &mut stdout, &mut stderr));
        let Served {
            ending,
            stopped,
            input_taken,
        } = match served {
            Ok(served) => served,
            Err(error) => {
                // The process may still run; without its pipes served nobody would end it or collect its end.
                supervisor.stop(id, Duration::from_millis(200));
                supervisor.release(id);
                return Err(Error::Io(error));
            }
        };
        if let Some(error) = stopped {
            return Err(error);
        }
        if stdout.overflow {
            return Err(Error::OutputTooLarge);
        }
        let stderr_truncated = stderr.tail.dropped() > 0;
        let stderr = stderr.tail.text();
        let code = match ending {
            Ending::Code(code) => code,
            Ending::Signal(signal) if STOP_SIGNALS.contains(&signal) => {
                return Err(Error::Cancelled);
            }
            Ending::Signal(_) | Ending::Unknown => {
                return Err(Error::Failed {
                    command,
                    code: None,
                    output: stderr,
                });
            }
        };
        if code == 0 && !input_taken {
            return Err(Error::Io(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                format!("{command} did not take all of its input"),
            )));
        }
        Ok(Output {
            code,
            stdout: stdout.kept,
            stderr,
            stderr_truncated,
            command,
            dir: call.dir.to_path_buf(),
            trace: None,
        })
    }

    /// Serves the pipes of the process `id` on this thread until it ended and they closed, or [`AFTERMATH`] after its
    /// end; stops it once it is cancelled, past its time or past the output limit.
    fn serve(
        &self,
        id: ProcessId,
        pipes: &mut Pipes,
        call: &mut Call<'_>,
        stdout: &mut Limited,
        stderr: &mut Errors,
    ) -> io::Result<Served> {
        let supervisor = &self.inner.supervisor;
        let deadline = match (call.timeout.map(|t| Instant::now() + t), self.inner.deadline) {
            (Some(own), Some(overall)) => Some(own.min(overall)),
            (own, overall) => own.or(overall),
        };
        let mut stopped = None;
        let mut ended: Option<(Ending, Instant)> = None;
        while pipes.open() {
            let look = match ended {
                Some((_, until)) => match until.checked_duration_since(Instant::now()) {
                    Some(left) if !left.is_zero() => left,
                    _ => break,
                },
                None => next_look(call, deadline, stopped.is_some()).map_or(END_LOOK, |look| look.min(END_LOOK)),
            };
            pipes.step(Some(look), &mut |stream, bytes| match stream {
                Stream::Stdout => stdout.push(bytes),
                Stream::Stderr => stderr.push(bytes, call.progress.as_deref_mut()),
            })?;
            if let Some(error) = pipes.take_output_error() {
                return Err(error);
            }
            if ended.is_none() {
                self.check_stop(id, call, deadline, stdout.overflow, &mut stopped);
                ended = supervisor
                    .wait(id, Duration::ZERO)
                    .map(|ending| (ending, Instant::now() + AFTERMATH));
            }
        }
        stderr.finish(call.progress.as_deref_mut());
        let ending = match ended {
            Some((ending, _)) => ending,
            None => loop {
                let look = next_look(call, deadline, stopped.is_some()).unwrap_or(STOPPED_LOOK);
                if let Some(ending) = supervisor.wait(id, look) {
                    break ending;
                }
                self.check_stop(id, call, deadline, stdout.overflow, &mut stopped);
            },
        };
        Ok(Served {
            ending,
            stopped,
            input_taken: pipes.input_complete(),
        })
    }

    fn check_stop(
        &self,
        id: ProcessId,
        call: &Call<'_>,
        deadline: Option<Instant>,
        outgrown: bool,
        stopped: &mut Option<Error>,
    ) {
        if stopped.is_some() {
            return;
        }
        if outgrown {
            *stopped = Some(Error::OutputTooLarge);
        } else if call.cancel.is_some_and(Cancel::is_cancelled) {
            *stopped = Some(Error::Cancelled);
        } else if deadline.is_some_and(|d| Instant::now() >= d) {
            *stopped = Some(Error::TimedOut);
        } else {
            return;
        }
        self.inner.supervisor.stop(id, STOP_GRACE);
    }
}

/// How a served process ended: its end, why it was stopped, and whether it took all of its input.
struct Served {
    ending: Ending,
    stopped: Option<Error>,
    input_taken: bool,
}

/// One git command: its arguments, folder, extra environment, input, limits and listeners.
pub(crate) struct Call<'a> {
    pub(crate) args: Vec<OsString>,
    pub(crate) dir: &'a Path,
    pub(crate) env: Vec<(OsString, OsString)>,
    pub(crate) input: Option<Vec<u8>>,
    pub(crate) timeout: Option<Duration>,
    pub(crate) cancel: Option<&'a Cancel>,
    pub(crate) progress: Option<&'a mut dyn FnMut(&str)>,
    pub(crate) policy: Policy,
    /// Whether git's trace2 events come back with the output, for a git there whose trace file is there.
    pub(crate) trace: bool,
}

impl<'a> Call<'a> {
    /// `git <args>` in `dir` under `policy`, with the local time limit.
    pub(crate) fn new<I, S>(dir: &'a Path, args: I, policy: Policy) -> Call<'a>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        Call {
            args: args.into_iter().map(|a| a.as_ref().to_os_string()).collect(),
            dir,
            env: Vec::new(),
            input: None,
            timeout: Some(LOCAL_TIMEOUT),
            cancel: None,
            progress: None,
            policy,
            trace: false,
        }
    }

    pub(crate) fn args<I, S>(mut self, args: I) -> Call<'a>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.args.extend(args.into_iter().map(|a| a.as_ref().to_os_string()));
        self
    }

    pub(crate) fn env(mut self, name: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> Call<'a> {
        self.env
            .push((name.as_ref().to_os_string(), value.as_ref().to_os_string()));
        self
    }

    pub(crate) fn envs(mut self, env: &[(OsString, OsString)]) -> Call<'a> {
        self.env.extend_from_slice(env);
        self
    }

    pub(crate) fn input(mut self, input: Vec<u8>) -> Call<'a> {
        self.input = Some(input);
        self
    }

    /// Lets the call run as long as it takes; for network operations and hooks, which can be cancelled instead.
    pub(crate) fn unlimited(mut self) -> Call<'a> {
        self.timeout = None;
        self
    }

    /// Has the trace2 events of a git there come back with its output.
    pub(crate) fn traced(mut self) -> Call<'a> {
        self.trace = true;
        self
    }

    /// Stops the call when `cancel` is requested.
    pub(crate) fn cancel(mut self, cancel: &'a Cancel) -> Call<'a> {
        self.cancel = Some(cancel);
        self
    }

    /// Hands each line or carriage-return-separated piece of standard error to `progress` as it arrives.
    pub(crate) fn progress(mut self, progress: &'a mut dyn FnMut(&str)) -> Call<'a> {
        self.progress = Some(progress);
        self
    }
}

/// What a finished git printed.
#[derive(Debug)]
pub(crate) struct Output {
    pub(crate) code: i32,
    pub(crate) stdout: Vec<u8>,
    /// The end of standard error, from a whole line once its start was dropped.
    pub(crate) stderr: String,
    /// Whether the start of standard error was dropped for its limit.
    pub(crate) stderr_truncated: bool,
    pub(crate) command: String,
    pub(crate) dir: PathBuf,
    /// The trace2 events of a git there that was asked for them.
    pub(crate) trace: Option<Vec<u8>>,
}

impl Output {
    /// Standard output as text, trimmed.
    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).trim().to_string()
    }

    /// Standard error, then standard output, for errors that show what git said; a line of `…` stands for the start
    /// of standard error that was dropped.
    pub(crate) fn said(&self) -> String {
        let stdout = String::from_utf8_lossy(&self.stdout);
        let stderr = if self.stderr_truncated {
            format!("…\n{}", self.stderr)
        } else {
            self.stderr.clone()
        };
        match (stderr.trim().is_empty(), stdout.trim().is_empty()) {
            (_, true) => stderr,
            (true, false) => stdout.into_owned(),
            (false, false) => format!("{}\n{}", stderr.trim_end(), stdout.trim_end()),
        }
    }
}

/// The typed error for a git that failed; specific commands look for their own cases first.
pub(crate) fn failure(output: &Output) -> Error {
    let said = output.said();
    if Said::GitMissing.in_text(&said) {
        Error::GitMissing
    } else if Said::NotARepository.in_text(&said) {
        Error::NotARepository {
            path: output.dir.clone(),
        }
    } else if Said::DubiousOwnership.in_text(&said) {
        Error::UnsafeRepository {
            path: output.dir.clone(),
            output: said,
        }
    } else if Said::AuthFailed.in_text(&said) {
        Error::AuthFailed { output: said }
    } else if Said::Network.in_text(&said) {
        Error::Network { output: said }
    } else {
        Error::Failed {
            command: output.command.clone(),
            code: Some(output.code),
            output: said,
        }
    }
}

/// How long the calling thread may wait before it looks at the call's cancel and time limit again; `None` for as long
/// as it takes.
fn next_look(call: &Call<'_>, deadline: Option<Instant>, stopped: bool) -> Option<Duration> {
    if stopped {
        return None;
    }
    let left = deadline.map(|d| d.saturating_duration_since(Instant::now()));
    if call.cancel.is_some() {
        Some(left.map_or(CANCEL_LOOK, |left| left.min(CANCEL_LOOK)))
    } else {
        left
    }
}

/// The login shell's environment without what would point git elsewhere, plus what keeps git from waiting for a
/// person who is not there.
pub(crate) fn prepared(environment: Vec<(String, String)>) -> Vec<(OsString, OsString)> {
    let mut prepared: Vec<(OsString, OsString)> = environment
        .into_iter()
        .filter(|(name, _)| !REPOSITORY_VARIABLES.contains(&name.as_str()) && !OWN_VARIABLES.contains(&name.as_str()))
        .map(|(name, value)| (name.into(), value.into()))
        .collect();
    for (name, value) in [
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_EDITOR", "true"),
        ("GIT_MERGE_AUTOEDIT", "no"),
        ("GIT_PAGER", "cat"),
        // A few errors are told apart by git's English words (`git_output.rs`); UTF-8 keeps hooks reading files as
        // before.
        ("LC_ALL", "en_US.UTF-8"),
        ("LANG", "en_US.UTF-8"),
    ] {
        prepared.push((name.into(), value.into()));
    }
    prepared
}

/// What the activity view shows, such as `git status`.
pub(crate) fn label(program: &Path, args: &[OsString]) -> String {
    let name = program
        .file_name()
        .map_or_else(|| "git".into(), |n| n.to_string_lossy().into_owned());
    let mut args = args.iter().map(|a| a.to_string_lossy());
    let mut words = vec![name];
    while let Some(arg) = args.next() {
        if arg == "-c" || arg == "-C" {
            args.next();
        } else if !arg.starts_with('-') {
            words.push(arg.into_owned());
            break;
        }
    }
    words.join(" ")
}

mod streams;

use streams::{Errors, Limited};

#[cfg(test)]
mod tests;
