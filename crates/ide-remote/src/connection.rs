//! One master connection per remote workspace (E25): `ssh -M -N` keeps it open and every terminal and agent of the
//! workspace goes through its socket, so the user answers ssh's questions once. Its end is the workspace's
//! disconnection.

use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use ide_core::diag::unless_missing;
use ide_core::{IgnoringPoison, LockIgnoringPoison};
use ide_process::tail::{self, Tail};
use ide_process::{Ending, Kind, ProcessId, Supervisor};

use crate::script::agent_script;
use crate::{SSH, Target, session};

mod phase;

use phase::{Changed, Close, Further, Machine, Masters};

/// How often the connection is looked at while it opens.
const CHECK_EVERY: Duration = Duration::from_millis(200);
/// How often an open connection looks whether a session asks for a further master.
const FURTHER_EVERY: Duration = Duration::from_millis(500);
/// How much of ssh's own messages is kept, for the reason of an end.
const MESSAGES: usize = 8 * 1024;
/// How long a question to a master over its socket may take, as ssh runs every `Match exec` line of the user's
/// configuration for it and one may wait for a network.
const CONTROL_LIMIT: Duration = Duration::from_secs(5);
/// How long `close` waits for the master to end, beyond the half second it has to end by itself.
const CLOSE_LIMIT: Duration = Duration::from_secs(3);
/// How long looking for programs there may take, whose login shell may read slow start files.
const PROBE_LIMIT: Duration = Duration::from_secs(60);
/// The start of a control socket's name, before the number of the process that made it.
const SOCKET_PREFIX: &str = "c-";
/// The name of the control socket of versions that did not name it for their process.
const UNNAMED_SOCKET: &str = "c";
/// The longest path a control socket may have: macOS allows 103 bytes, ssh adds 17 while it opens the socket and a
/// further master's name 2 more.
const MAX_CONTROL_PATH: usize = 103 - 17 - 2;

/// The control socket of a new connection in `dir`, named for this process and this connection: a later start of
/// the app tells by the name which sockets no running instance owns, and a connection that replaces another in the
/// same folder never meets the master of the one before. ssh adds 17 bytes while it opens the socket, and
/// the path must stay under the 104 macOS allows.
pub fn control_path(dir: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("{SOCKET_PREFIX}{}-{n}", std::process::id());
    let path = dir.join(&name);
    if path.as_os_str().len() <= MAX_CONTROL_PATH {
        return path;
    }
    short_dir(dir).map_or(path, |short| short.join(name))
}

/// The folder for control sockets whose own folder lies too deep, such as a long user name's: one under `/tmp` for the
/// owner of `dir`, used only while it is a real folder of theirs that others cannot enter.
fn short_dir(dir: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    let owner = std::fs::metadata(dir).ok()?.uid();
    let short = short_dir_of(owner);
    match std::fs::DirBuilder::new().mode(0o700).create(&short) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => {
            ide_core::diag::report("ssh sockets", format!("{}: {error}", short.display()));
            return None;
        }
    }
    let meta = std::fs::symlink_metadata(&short).ok()?;
    (meta.is_dir() && meta.uid() == owner && meta.permissions().mode() & 0o077 == 0).then_some(short)
}

fn short_dir_of(owner: u32) -> PathBuf {
    PathBuf::from(format!("/tmp/ide-remote-{owner}"))
}

/// Ends the masters that the control sockets in `remote` and the folders below it, where earlier versions kept them,
/// lead to where the instance of the app that made them is gone, as a crash leaves them running in their own process
/// group, and removes those sockets and the files beside them; those of instances that run stay. The unnamed sockets
/// of earlier versions go only where `alone` says no other instance of the app runs, as they name no owner. Blocks for
/// a few seconds at most per socket; run it off the main thread.
pub fn end_stale(remote: &Path, alone: bool) {
    use std::os::unix::fs::MetadataExt;
    let Some(entries) = unless_missing("ssh sockets", remote, std::fs::read_dir(remote)) else {
        return;
    };
    if let Some(short) = std::fs::metadata(remote)
        .ok()
        .and_then(|meta| std::fs::read_dir(short_dir_of(meta.uid())).ok())
    {
        short.flatten().for_each(|entry| end_left_behind(&entry, alone));
    }
    for entry in entries.flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let folder = entry.path();
            let Some(below) = unless_missing("ssh sockets", &folder, std::fs::read_dir(&folder)) else {
                continue;
            };
            below.flatten().for_each(|entry| end_left_behind(&entry, alone));
        } else {
            end_left_behind(&entry, alone);
        }
    }
}

fn end_left_behind(entry: &std::fs::DirEntry, alone: bool) {
    let Ok(kind) = entry.file_type() else { return };
    if kind.is_dir() || !left_behind(&entry.file_name().to_string_lossy(), alone) {
        return;
    }
    if kind.is_socket() {
        // Without the user's configuration, whose `Match exec` lines would run for nothing.
        let mut exit = Command::new(SSH);
        exit.args(["-F", "/dev/null", "-S"])
            .arg(entry.path())
            .args(["-O", "exit", "--", "localhost"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        succeeds_within(exit, CONTROL_LIMIT, "ssh -O exit");
    }
    let _ = std::fs::remove_file(entry.path());
}

/// Whether the control socket named `name` belongs to no instance of the app that runs: one named for a process that
/// is gone, or, where this instance runs `alone`, one of the versions that did not name it.
fn left_behind(name: &str, alone: bool) -> bool {
    if name == UNNAMED_SOCKET {
        return alone;
    }
    let owner = name
        .strip_prefix(SOCKET_PREFIX)
        .and_then(|rest| rest.split('-').next())
        .and_then(|pid| pid.parse::<u32>().ok());
    owner.is_some_and(|pid| pid != std::process::id() && !ide_core::system::exists(pid))
}

/// Runs `command` and says whether it succeeded within `limit`; one that takes longer ends with its process group.
fn succeeds_within(command: Command, limit: Duration, label: &str) -> bool {
    let supervisor = Supervisor::global();
    let spawned = match supervisor.spawn_awaited(command, Kind::Tool, label) {
        Ok(spawned) => spawned,
        Err(error) => {
            ide_core::diag::report(label, error);
            return false;
        }
    };
    match supervisor.wait(spawned.id, limit) {
        Some(ending) => ending == Ending::Code(0),
        None => {
            supervisor.release(spawned.id);
            supervisor.stop(spawned.id, Duration::ZERO);
            false
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Not opened yet, or closed by the user.
    Closed,
    /// ssh connects and may be asking questions.
    Connecting,
    /// Terminals and agents can start.
    Connected,
    /// It was open and ended, with ssh's last message.
    Disconnected(String),
    /// It did not open, with ssh's last message.
    Failed(String),
}

/// What a look at the machine found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Probe {
    /// The home folder there.
    pub home: Option<String>,
    /// The programs asked about that are installed there.
    pub installed: Vec<String>,
    /// The host's processor and Dango server.
    pub server: crate::found::Found,
}

impl Probe {
    /// What `output` of the probe's script says about `programs`.
    pub(crate) fn read(output: &str, programs: &[&str]) -> Probe {
        let mut probe = Probe::default();
        for line in output.lines() {
            if probe.server.read_line(line) {
                continue;
            }
            match line.strip_prefix("HOME=") {
                Some(home) if home.starts_with('/') => probe.home = Some(home.to_string()),
                Some(_) => {}
                None if programs.contains(&line) => probe.installed.push(line.to_string()),
                None => {}
            }
        }
        probe
    }
}

/// The master connection of one remote workspace.
pub struct Connection {
    target: Target,
    control: PathBuf,
    askpass: Vec<(String, String)>,
    /// Options before all others, such as a configuration file of a test's own.
    options: Vec<String>,
    machine: Mutex<Machine>,
    /// Told whenever the masters of a connection that closed are gone.
    ended: Condvar,
    base: Option<PathBuf>,
    /// How long a question to the master may take.
    limit: Duration,
}

impl Connection {
    /// The connection to `target` through the socket at `control`, which is its own (`control_path`), with `askpass`
    /// the variables that have ssh ask through the app (`askpass::environment`).
    pub fn new(target: Target, control: PathBuf, askpass: Vec<(String, String)>) -> Arc<Connection> {
        Connection::with_options(target, control, askpass, Vec::new(), None)
    }

    /// The connection `new` makes, with `options` before ssh's others, such as `-F` and a configuration file, of the
    /// workspace whose folder on this Mac is `base`.
    pub fn with_options(
        target: Target,
        control: PathBuf,
        askpass: Vec<(String, String)>,
        options: Vec<String>,
        base: Option<PathBuf>,
    ) -> Arc<Connection> {
        Arc::new(Connection {
            target,
            control,
            askpass,
            options,
            machine: Mutex::new(Machine::new()),
            ended: Condvar::new(),
            base,
            limit: CONTROL_LIMIT,
        })
    }

    pub fn target(&self) -> &Target {
        &self.target
    }

    /// What the connection does now; each step of [`Machine`] leaves it whole.
    fn machine(&self) -> std::sync::MutexGuard<'_, Machine> {
        self.machine.lock_ignoring_poison()
    }

    /// Where the connection is; one that still ends counts as closed already, or as connecting once it is to open again.
    pub fn state(&self) -> State {
        self.machine().state()
    }

    /// Opens the master connection unless one is open or opening, and right after its end while one closes; `changed`
    /// hears every later state on a thread of the connection's own.
    pub fn open(self: &Arc<Self>, changed: impl Fn(&State) + Send + Sync + 'static) {
        self.open_for(&(Arc::new(changed) as Changed));
    }

    fn open_for(self: &Arc<Self>, changed: &Changed) {
        let messages = Arc::new(Mutex::new(Tail::new(MESSAGES)));
        let started = {
            let mut machine = self.machine();
            if !machine.may_open(changed) {
                return;
            }
            // Under the lock, so that closing finds the master and nobody removes the files of the one that starts.
            match self.start_master(&messages) {
                Ok(id) => Ok((id, machine.started(id))),
                Err(error) => {
                    machine.not_started(error.to_string());
                    Err(State::Failed(error.to_string()))
                }
            }
        };
        changed(&State::Connecting);
        let (id, opening) = match started {
            Ok(started) => started,
            Err(failed) => return changed(&failed),
        };
        let (this, hears) = (self.clone(), changed.clone());
        let watched = std::thread::Builder::new()
            .name("remote-connection".into())
            .spawn(move || this.watch(id, opening, &messages, &hears));
        if let Err(error) = watched {
            self.broke(opening, error.to_string(), changed);
        }
    }

    /// Starts ssh as the first master, what it writes going to `messages`.
    fn start_master(&self, messages: &Arc<Mutex<Tail>>) -> std::io::Result<ProcessId> {
        // Only this connection's own master used the socket, and it ended with the opening before.
        self.clear_files();
        if let Some(dir) = self.control.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let spawned = Supervisor::global().spawn(
            self.master_command(&self.control),
            Kind::Tool,
            format!("ssh {}", self.target.account()),
        )?;
        if let Some(stderr) = spawned.stderr
            && let Err(error) = tail::collect(stderr, messages.clone())
        {
            ide_core::diag::report("reading what ssh says", error);
        }
        Ok(spawned.id)
    }

    /// Ends the master connection, and with it every terminal and agent that went through it. Returns once the
    /// master is gone, within a few seconds; run it off the main thread.
    pub fn close(self: &Arc<Self>) {
        let close = self.machine().close();
        match close {
            Close::End(masters) => self.end(masters),
            Close::Underway => {
                let machine = self.machine();
                drop((self.ended.wait_while(machine, |machine| machine.is_closing())).ignoring_poison());
            }
        }
    }

    /// `close` without waiting: the connection is closed from now on, and one opened meanwhile opens right after its
    /// end.
    pub fn close_behind(self: &Arc<Self>) {
        let close = self.machine().close();
        if let Close::End(masters) = close {
            let this = self.clone();
            ide_core::thread::detach_or_run("closing a remote connection", move || this.end(masters));
        }
    }

    /// Ends `masters`, whose connection closes, then makes the opening that waited for that.
    fn end(self: &Arc<Self>, masters: Option<Masters>) {
        if let Some(masters) = masters {
            let supervisor = Supervisor::global();
            let ids = || std::iter::once(masters.first).chain(masters.more.iter().map(|master| master.id));
            for id in ids() {
                supervisor.stop(id, Duration::from_millis(500));
            }
            for id in ids() {
                if supervisor.wait(id, CLOSE_LIMIT).is_none() {
                    ide_core::diag::report("closing a remote connection", "ssh still runs");
                }
            }
        }
        self.clear_files();
        let next = self.machine().ended();
        self.ended.notify_all();
        if let Some(changed) = next {
            self.open_for(&changed);
        }
    }

    /// The first master of `opening` is gone, or nobody would hear of its end, for the reason `message`.
    fn broke(self: &Arc<Self>, opening: u64, message: String, changed: &Changed) {
        let broke = self.machine().broke(opening, message);
        if let Some((becomes, masters)) = broke {
            changed(&becomes);
            self.end(Some(masters));
        }
    }

    /// `script` run in `/bin/sh` there, without a terminal, its three pipes ready for the caller.
    pub fn command(&self, script: &str) -> Command {
        let mut command = self.forward().command(script);
        command.envs(self.askpass.iter().map(|(name, value)| (name, value)));
        command
    }

    /// A `/bin/sh` there on a connection of its own that forwards this Mac's ssh agent, for the one job the user chose
    /// that for; a client of the master could forward only if the master itself forwarded for every session.
    pub fn agent_shell(&self) -> Command {
        let mut command = Command::new(SSH);
        command
            .args(&self.options)
            .args(["-T", "-A", "-o", "ControlPath=none", "-o", "ControlMaster=no"])
            .args(["-o", "ConnectTimeout=20"])
            .args(self.target.port_args())
            .args([
                "--",
                &self.target.destination(),
                &crate::script::through_any_shell("exec /bin/sh"),
            ])
            .envs(self.askpass.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// What a stand-in needs to start a program through this connection.
    pub fn forward(&self) -> crate::Forward {
        crate::Forward {
            target: self.target.clone(),
            control: self.control.clone(),
            options: self.options.clone(),
            base: self.base.clone(),
        }
    }

    /// The local program and arguments of a terminal: `/bin/sh` waits until the connection is open, saying
    /// `waiting` once, then hands over to `app` in the terminal mode with `command` for the shell there and the
    /// forward saved in `bin`.
    pub fn terminal_program(&self, command: &str, waiting: &str, app: &Path, bin: &Path) -> (PathBuf, Vec<String>) {
        let quoted = |args: Vec<String>| {
            args.iter()
                .map(|arg| crate::script::quote(arg))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let mut check = self.options.clone();
        check.extend([
            "-S".to_string(),
            self.control.to_string_lossy().into_owned(),
            "-O".into(),
            "check".into(),
        ]);
        check.extend(self.target.port_args());
        check.extend(["--".to_string(), self.target.destination()]);
        let script = format!(
            "w=0;while ! {ssh} {check} 2>/dev/null;do [ $w = 0 ]&&printf '%s\\r\\n' {waiting};w=1;sleep 0.3;done;exec {open}",
            ssh = SSH,
            check = quoted(check),
            waiting = crate::script::quote(waiting),
            open = quoted(vec![
                app.to_string_lossy().into_owned(),
                crate::stand_in::TERMINAL_MODE.into(),
                bin.join(crate::forward::FORWARD).to_string_lossy().into_owned(),
                command.to_string(),
            ]),
        );
        (PathBuf::from("/bin/sh"), vec!["-c".into(), script])
    }

    /// `local`, a program as it would start on this Mac, started there instead: by its name in the `PATH` there, with
    /// its arguments, in the target's folder, with only the variables named in `keep`.
    pub fn wrap(&self, local: &Command, keep: &[&str]) -> Command {
        let program = Path::new(local.get_program())
            .file_name()
            .map_or_else(|| local.get_program().to_string_lossy(), |name| name.to_string_lossy())
            .into_owned();
        let args: Vec<String> = local.get_args().map(|arg| arg.to_string_lossy().into_owned()).collect();
        let env: Vec<(String, String)> = local
            .get_envs()
            .filter_map(|(name, value)| {
                let name = name.to_string_lossy();
                let value = value?.to_string_lossy().into_owned();
                keep.contains(&name.as_ref()).then(|| (name.into_owned(), value))
            })
            .collect();
        self.command(&agent_script(&self.target.folder, &program, &args, &env))
    }

    /// The home folder there and which of `programs` the `PATH` there has, as an agent started through `wrap` finds
    /// them.
    pub fn probe(&self, programs: &[&str]) -> Probe {
        let mut script = String::from("printf 'HOME=%s\\n' \"$HOME\";for p in");
        for program in programs {
            script.push(' ');
            script.push_str(&crate::script::quote(program));
        }
        script.push_str(";do command -v \"$p\" >/dev/null 2>&1&&echo \"$p\";done;");
        script.push_str(crate::found::Found::PROBE);
        let probe = agent_script("", "/bin/sh", &["-c".into(), script], &[]);
        let output = match self.run(&probe, "looking at a remote machine", Vec::new(), PROBE_LIMIT) {
            Ok((output, _)) => output,
            Err(failure) => {
                ide_core::diag::report("looking at a remote machine", failure);
                return Probe::default();
            }
        };
        if !output.succeeded() {
            let said = last_message(&output.stderr.text);
            ide_core::diag::report("looking at a remote machine", format!("{:?}: {said}", output.ending));
        }
        Probe::read(&String::from_utf8_lossy(&output.stdout), programs)
    }

    fn master_command(&self, control: &Path) -> Command {
        let mut command = Command::new(SSH);
        command
            .args(&self.options)
            .args(["-M", "-N", "-S"])
            .arg(control)
            .args([
                "-o",
                "ControlPersist=no",
                "-o",
                "ServerAliveInterval=15",
                "-o",
                "ServerAliveCountMax=3",
            ])
            .args(["-o", "ConnectTimeout=20"])
            .args(self.target.port_args())
            .args(["--", &self.target.destination()])
            .envs(self.askpass.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        command
    }

    fn control_command(&self, control: &Path, operation: &str) -> Command {
        let mut command = Command::new(SSH);
        command
            .args(&self.options)
            .arg("-S")
            .arg(control)
            .args(["-O", operation])
            .args(self.target.port_args())
            .args(["--", &self.target.destination()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    /// Whether a master answers at the socket `control` within the connection's limit.
    fn check(&self, control: &Path) -> bool {
        control.exists() && succeeds_within(self.control_command(control, "check"), self.limit, "ssh -O check")
    }

    /// Opens a further master where a session the server refused asked for one (`session`), and notes which of them
    /// are open; one that does not open, as when the user cancels signing in, is the last.
    fn follow_further(&self, opening: u64) {
        let supervisor = Supervisor::global();
        let asked: Vec<PathBuf> = {
            let mut machine = self.machine();
            let Some(Masters { more, .. }) = machine.masters(opening) else {
                return;
            };
            more.retain(|master| {
                if supervisor.wait(master.id, Duration::ZERO).is_none() {
                    return true;
                }
                let _ = std::fs::remove_file(&master.control);
                if !master.ready
                    && let Err(error) = std::fs::write(session::full(&self.control), "")
                {
                    ide_core::diag::report("noting that a server takes no further ssh connection", error);
                }
                false
            });
            let unready = more.iter().filter(|master| !master.ready);
            unready.map(|master| master.control.clone()).collect()
        };
        // Without the lock, as ssh may take seconds to answer.
        let ready: Vec<PathBuf> = asked.into_iter().filter(|control| self.check(control)).collect();
        let mut machine = self.machine();
        let Some(Masters { more, .. }) = machine.masters(opening) else {
            return;
        };
        for master in more.iter_mut().filter(|master| ready.contains(&master.control)) {
            master.ready = true;
        }
        let wanted = session::wanted(&self.control);
        let Some(text) = unless_missing("ssh sockets", &wanted, std::fs::read_to_string(&wanted)) else {
            return;
        };
        let _ = std::fs::remove_file(&wanted);
        let tried = text.trim().parse::<usize>().unwrap_or_default();
        if more.iter().any(|master| !master.ready) || tried <= more.len() || session::full(&self.control).exists() {
            return;
        }
        let free = (1..session::MASTERS)
            .map(|n| session::socket(&self.control, n))
            .find(|control| more.iter().all(|master| master.control != *control));
        let Some(control) = free else { return };
        let label = format!("ssh {}", self.target.account());
        let mut command = self.master_command(&control);
        command.stderr(Stdio::null());
        match supervisor.spawn(command, Kind::Tool, label) {
            Ok(spawned) => more.push(Further {
                control,
                id: spawned.id,
                ready: false,
            }),
            Err(error) => ide_core::diag::report("opening a further ssh connection", error),
        }
    }

    /// Removes the sockets and marks, which only this connection uses.
    fn clear_files(&self) {
        for n in 0..session::MASTERS {
            let _ = std::fs::remove_file(session::socket(&self.control, n));
        }
        let _ = std::fs::remove_file(session::wanted(&self.control));
        let _ = std::fs::remove_file(session::full(&self.control));
    }

    fn watch(self: &Arc<Self>, id: ProcessId, opening: u64, messages: &Mutex<Tail>, changed: &Changed) {
        let mut connected = false;
        loop {
            let wait = if connected { FURTHER_EVERY } else { CHECK_EVERY };
            if Supervisor::global().wait(id, wait).is_some() {
                break;
            }
            if self.machine().masters(opening).is_none() {
                return;
            }
            if !connected && self.check(&self.control) {
                if !self.machine().connected(opening) {
                    return;
                }
                connected = true;
                changed(&State::Connected);
            }
            if connected {
                self.follow_further(opening);
            }
        }
        let message = last_message(&messages.lock_ignoring_poison().text());
        self.broke(opening, message, changed);
    }
}

/// The last line ssh wrote, which says why it ended.
fn last_message(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .unwrap_or_default()
        .to_string()
}

#[cfg(test)]
mod tests;
