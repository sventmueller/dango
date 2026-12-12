//! One master connection per remote workspace (E25): `ssh -M -N` keeps it open and every terminal and agent of the
//! workspace goes through its socket, so the user answers ssh's questions once. Its end is the workspace's
//! disconnection.

use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_process::tail::{self, Tail};
use ide_process::{Ending, Kind, ProcessId, Supervisor};

use crate::script::agent_script;
use crate::{SSH, Target, session};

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
/// the path must stay under the 104 macOS allows (R25).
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

/// The folder for control sockets whose own folder lies too deep (R25), such as a long user name's: one under `/tmp`
/// for the owner of `dir`, used only while it is a real folder of theirs that others cannot enter.
fn short_dir(dir: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    let owner = std::fs::metadata(dir).ok()?.uid();
    let short = short_dir_of(owner);
    match std::fs::DirBuilder::new().mode(0o700).create(&short) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return None,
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
    let Ok(entries) = std::fs::read_dir(remote) else {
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
            let Ok(below) = std::fs::read_dir(entry.path()) else {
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
    let Ok(spawned) = supervisor.spawn_awaited(command, Kind::Tool, label) else {
        return false;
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

/// Where a connection is.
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
    pub server: crate::server::Found,
}

impl Probe {
    /// What `output` of the probe's script says about `programs`.
    fn read(output: &str, programs: &[&str]) -> Probe {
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

/// A master beside the first.
struct Further {
    control: PathBuf,
    id: ProcessId,
    ready: bool,
}

/// The master connection of one remote workspace.
pub struct Connection {
    target: Target,
    control: PathBuf,
    askpass: Vec<(String, String)>,
    /// Options before all others, such as a configuration file of a test's own.
    options: Vec<String>,
    state: Mutex<State>,
    master: Mutex<Option<ProcessId>>,
    /// The further masters, for sessions the server refused on the first.
    more: Mutex<Vec<Further>>,
    base: Option<PathBuf>,
    /// Counts the openings, so that a watcher of an earlier one stays quiet.
    opening: AtomicU64,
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
            state: Mutex::new(State::Closed),
            master: Mutex::new(None),
            more: Mutex::new(Vec::new()),
            base,
            opening: AtomicU64::new(0),
            limit: CONTROL_LIMIT,
        })
    }

    /// The machine and folder it reaches.
    pub fn target(&self) -> &Target {
        &self.target
    }

    /// Where it is now.
    pub fn state(&self) -> State {
        self.state.lock_ignoring_poison().clone()
    }

    /// Opens the master connection unless one is open or opening; `changed` hears every later state on a thread of
    /// the connection's own.
    pub fn open(self: &Arc<Self>, changed: impl Fn(&State) + Send + Sync + 'static) {
        if matches!(self.state(), State::Connecting | State::Connected) {
            return;
        }
        let opening = self.opening.fetch_add(1, Ordering::SeqCst) + 1;
        // Only this connection's own master used the socket, and it ended with the opening before.
        self.clear_files();
        if let Some(dir) = self.control.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        self.set(State::Connecting, &changed);
        let messages = Arc::new(Mutex::new(Tail::new(MESSAGES)));
        let spawned = Supervisor::global().spawn(
            self.master_command(&self.control),
            Kind::Tool,
            format!("ssh {}", self.target.account()),
        );
        let spawned = match spawned {
            Ok(spawned) => spawned,
            Err(error) => {
                self.set(State::Failed(error.to_string()), &changed);
                return;
            }
        };
        if let Some(stderr) = spawned.stderr {
            let _ = tail::collect(stderr, messages.clone());
        }
        *self.master.lock_ignoring_poison() = Some(spawned.id);
        let this = self.clone();
        let watched = std::thread::Builder::new()
            .name("remote-connection".into())
            .spawn(move || this.watch(spawned.id, opening, &messages, &changed));
        if watched.is_err() {
            Supervisor::global().stop(spawned.id, Duration::ZERO);
        }
    }

    /// Ends the master connection, and with it every terminal and agent that went through it. Returns once the
    /// master is gone, so that an opening after it cannot meet the old one, within a few seconds; run it off the main
    /// thread.
    pub fn close(&self) {
        self.opening.fetch_add(1, Ordering::SeqCst);
        if let Some(id) = self.master.lock_ignoring_poison().take() {
            let supervisor = Supervisor::global();
            supervisor.stop(id, Duration::from_millis(500));
            let _ = supervisor.wait(id, CLOSE_LIMIT);
        }
        self.end_further();
        self.clear_files();
        *self.state.lock_ignoring_poison() = State::Closed;
    }

    /// `script` run in `/bin/sh` there, without a terminal, its three pipes ready for the caller.
    pub fn command(&self, script: &str) -> Command {
        let mut command = self.forward().command(script);
        command.envs(self.askpass.iter().map(|(name, value)| (name, value)));
        command
    }

    /// A `/bin/sh` there on a connection of its own that forwards this Mac's ssh agent, for the one job the user chose
    /// that for (E212); a client of the master could forward only if the master itself forwarded for every session.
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
                bin.join(crate::stand_in::FORWARD).to_string_lossy().into_owned(),
                command.to_string(),
            ]),
        );
        (PathBuf::from("/bin/sh"), vec!["-c".into(), script])
    }

    /// `local`, a program as it would start on this Mac, started there instead: by its name in the `PATH` there, with
    /// its arguments, in the target's folder, with only the variables named in `keep` (R24).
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
        script.push_str(crate::server::Found::PROBE);
        let probe = agent_script("", "/bin/sh", &["-c".into(), script], &[]);
        let Ok(output) = self.command(&probe).stdin(Stdio::null()).output() else {
            return Probe::default();
        };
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
    fn follow_further(&self) {
        let supervisor = Supervisor::global();
        let mut more = self.more.lock_ignoring_poison();
        more.retain(|master| {
            if supervisor.wait(master.id, Duration::ZERO).is_none() {
                return true;
            }
            let _ = std::fs::remove_file(&master.control);
            if !master.ready {
                let _ = std::fs::write(session::full(&self.control), "");
            }
            false
        });
        for master in more.iter_mut().filter(|master| !master.ready) {
            master.ready = self.check(&master.control);
        }
        let wanted = session::wanted(&self.control);
        let Ok(text) = std::fs::read_to_string(&wanted) else {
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

    fn end_further(&self) {
        let supervisor = Supervisor::global();
        let more = std::mem::take(&mut *self.more.lock_ignoring_poison());
        for master in &more {
            supervisor.stop(master.id, Duration::from_millis(500));
        }
        for master in &more {
            let _ = supervisor.wait(master.id, CLOSE_LIMIT);
            let _ = std::fs::remove_file(&master.control);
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

    fn set(&self, state: State, changed: &impl Fn(&State)) {
        *self.state.lock_ignoring_poison() = state.clone();
        changed(&state);
    }

    fn watch(&self, id: ProcessId, opening: u64, messages: &Mutex<Tail>, changed: &impl Fn(&State)) {
        let current = || self.opening.load(Ordering::SeqCst) == opening;
        let mut connected = false;
        loop {
            let wait = if connected { FURTHER_EVERY } else { CHECK_EVERY };
            if Supervisor::global().wait(id, wait).is_some() {
                break;
            }
            if !current() {
                return;
            }
            if !connected && self.check(&self.control) {
                connected = true;
                self.set(State::Connected, changed);
            }
            if connected {
                self.follow_further();
            }
        }
        if !current() {
            return;
        }
        *self.master.lock_ignoring_poison() = None;
        self.end_further();
        let message = last_message(&messages.lock_ignoring_poison().text());
        self.set(
            if connected {
                State::Disconnected(message)
            } else {
                State::Failed(message)
            },
            changed,
        );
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
mod tests {
    use super::*;

    fn connection() -> Arc<Connection> {
        Connection::new(
            Target {
                host: "box".into(),
                port: Some(2222),
                user: Some("sven".into()),
                folder: "~/app".into(),
            },
            PathBuf::from("/tmp/c"),
            Vec::new(),
        )
    }

    #[test]
    fn every_command_goes_through_the_socket_to_the_destination() {
        let connection = connection();
        let mut local = Command::new("/Users/me/.local/bin/claude");
        local
            .args(["--output-format", "stream-json"])
            .env("SECRET_KEY", "x")
            .env("CLAUDE_CODE_ENTRYPOINT", "tapa");
        let wrapped = connection.wrap(&local, &["CLAUDE_CODE_ENTRYPOINT"]);
        let args: Vec<String> = wrapped.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(
            &args[..13],
            [
                "-T",
                "-o",
                "BatchMode=yes",
                "-S",
                "/tmp/c",
                "-o",
                "ControlMaster=no",
                "-o",
                "ProxyCommand=/usr/bin/false",
                "-o",
                "LogLevel=ERROR",
                "-p",
                "2222"
            ]
        );
        assert_eq!(args[14], "sven@box");
        let encoded = args[15].split("printf %s ").nth(1).unwrap().split('|').next().unwrap();
        let output = Command::new("/bin/sh")
            .args(["-c", &format!("printf %s {encoded}|base64 -D")])
            .output()
            .unwrap();
        let script = String::from_utf8_lossy(&output.stdout);
        assert!(script.contains("cd \"$HOME\"/'app'||exit 1;"), "{script}");
        assert!(script.ends_with("exec env 'CLAUDE_CODE_ENTRYPOINT=tapa' 'claude' '--output-format' 'stream-json'"));
        assert!(!script.contains("SECRET_KEY"), "only the variables kept travel (R24)");
    }

    #[test]
    fn the_shell_that_forwards_the_agent_has_a_connection_of_its_own() {
        let shell = connection().agent_shell();
        let args: Vec<String> = shell.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert!(args.contains(&"-A".to_string()));
        assert!(args.contains(&"ControlPath=none".to_string()), "{args:?}");
        assert!(!args.contains(&"-S".to_string()), "not through the master");
        assert!(args.contains(&"sven@box".to_string()));
    }

    #[test]
    fn a_terminal_waits_for_the_connection_then_opens_the_shell_there() {
        let connection = connection();
        let (program, args) = connection.terminal_program(
            "exec /bin/sh -c 'x'",
            "Verbinde mit sven@box …",
            Path::new("/Applications/The App"),
            Path::new("/tmp/bin"),
        );
        assert_eq!(program, PathBuf::from("/bin/sh"));
        assert_eq!(args[0], "-c");
        let script = &args[1];
        assert!(
            script.contains("'-S' '/tmp/c' '-O' 'check' '-p' '2222' '--' 'sven@box'"),
            "{script}"
        );
        assert!(
            script.ends_with(r#"exec '/Applications/The App' '--remote-terminal' '/tmp/bin/.forward.json' 'exec /bin/sh -c '\''x'\'''"#),
            "{script}"
        );
        assert!(script.contains("'Verbinde mit sven@box …'"));
    }

    #[test]
    fn the_probe_reads_the_home_folder_and_the_programs_installed() {
        let probe = Probe::read(
            "HOME=/home/sven\nclaude\nmotd line\nopencode\n",
            &["claude", "codex", "opencode"],
        );
        assert_eq!(probe.home.as_deref(), Some("/home/sven"));
        assert_eq!(probe.installed, ["claude", "opencode"]);
        assert_eq!(Probe::read("HOME=\n", &["claude"]), Probe::default());
    }

    /// A connection whose ssh reads a configuration that holds every command in a `Match exec` for a minute, as one
    /// that waits for a network may, with its socket in a folder of its own.
    fn held(dir: &Path) -> Arc<Connection> {
        let config = dir.join("config");
        std::fs::write(&config, "Match exec \"sleep 60\"\n  User x\n").unwrap();
        let options = vec!["-F".to_string(), config.to_string_lossy().into_owned()];
        Connection::with_options(connection().target.clone(), dir.join("c"), Vec::new(), options, None)
    }

    #[test]
    fn opening_runs_no_ssh_on_the_calling_thread() {
        let dir = ide_core::testing::scratch("remote-open");
        let connection = held(&dir);
        std::fs::write(dir.join("c"), "").unwrap();
        let started = std::time::Instant::now();
        connection.open(|_| {});
        let took = started.elapsed();
        let master = connection.master.lock_ignoring_poison().expect("the master started");
        connection.close();
        assert!(took < Duration::from_secs(5), "{took:?}");
        assert_eq!(connection.state(), State::Closed);
        assert!(
            Supervisor::global().wait(master, Duration::ZERO).is_some(),
            "close waits for the master's end"
        );
        assert!(!dir.join("c").exists());
    }

    #[test]
    fn a_question_to_the_master_gives_up_at_its_limit() {
        let dir = ide_core::testing::scratch("remote-check");
        let connection = Connection {
            limit: Duration::from_millis(300),
            ..Arc::into_inner(held(&dir)).unwrap()
        };
        std::os::unix::net::UnixListener::bind(dir.join("c")).unwrap();
        let started = std::time::Instant::now();
        assert!(!connection.check(&connection.control));
        let took = started.elapsed();
        assert!(took < Duration::from_secs(5), "{took:?}");
    }

    #[test]
    fn sockets_of_instances_that_are_gone_are_ended_and_removed() {
        use std::os::unix::net::UnixListener;
        let remote = ide_core::testing::scratch("remote-stale");
        let dir = remote.join("w");
        std::fs::create_dir_all(&dir).unwrap();
        let mut gone = Command::new("/usr/bin/true").spawn().unwrap();
        gone.wait().unwrap();
        let ours = control_path(&dir);
        let unnamed = dir.join(UNNAMED_SOCKET);
        let left = dir.join(format!("{SOCKET_PREFIX}{}-0", gone.id()));
        let other = dir.join("bin");
        for path in [&ours, &unnamed, &other] {
            UnixListener::bind(path).unwrap();
        }
        let above = remote.join(format!("{SOCKET_PREFIX}{}-1", gone.id()));
        let mark = remote.join(format!("{SOCKET_PREFIX}{}-1.more", gone.id()));
        drop(UnixListener::bind(&above).unwrap());
        std::fs::write(&mark, "1").unwrap();
        let master = UnixListener::bind(&left).unwrap();
        let asked = std::thread::spawn(move || master.accept().is_ok());
        end_stale(&remote, false);
        assert!(
            unnamed.exists(),
            "an earlier version's unnamed socket stays while another instance runs, which may own it"
        );
        end_stale(&remote, true);
        assert!(asked.join().unwrap(), "ssh asked the master left behind to exit");
        assert!(!left.exists() && !unnamed.exists() && !above.exists() && !mark.exists());
        assert!(
            ours.exists() && other.exists(),
            "this instance's socket and other files stay"
        );
    }

    #[test]
    fn the_last_line_of_ssh_says_why_it_ended() {
        assert_eq!(
            last_message("Warning: x\nsven@box: Permission denied (publickey,password).\n\n"),
            "sven@box: Permission denied (publickey,password)."
        );
        assert_eq!(last_message(""), "");
    }

    #[test]
    fn a_control_socket_too_deep_for_macos_goes_to_a_short_folder_of_the_user() {
        let scratch = ide_core::testing::scratch("remote-deep");
        let deep = scratch.join("a".repeat(70));
        std::fs::create_dir_all(&deep).unwrap();
        let path = control_path(&deep);
        assert!(path.as_os_str().len() <= MAX_CONTROL_PATH, "{}", path.display());
        let owner = std::os::unix::fs::MetadataExt::uid(&std::fs::metadata(&deep).unwrap());
        assert_eq!(path.parent(), Some(short_dir_of(owner).as_path()));
        let shallow = control_path(Path::new("/tmp"));
        assert_eq!(shallow.parent(), Some(Path::new("/tmp")));
    }
}
