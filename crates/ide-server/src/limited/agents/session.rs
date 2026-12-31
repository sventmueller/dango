//! The session itself: its folders, its exit, the look at its hull, the look at the agent's version and the run.

use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use ide_core::Cancel;
use ide_process::complete::{Failure, Finished, Limits, Run, Started};
use ide_process::private_dir::PrivateDir;
use ide_process::sandbox::Hull;
use ide_process::{Kind, Supervisor};

use super::launch::{self, Launch, Place, Tools};
use super::{Agent, Ended, Leak, NotDone, SignIn, Task, Works};
use crate::limited::exit::tunnel::Tunnel;
use crate::limited::exit::{Allowance, Door, Exit, Fault, Only, Spent};
use crate::limited::inside::{self, Finding};
use crate::limited::leftovers;
use crate::limited::logins::{self, Login, Talk};
use crate::limited::reader::plain;
use crate::limited::toolbox::{self, ToolDoor};
use crate::tool_proofs::random;

/// The longest prompt in bytes; Linux takes no argument of 128 KiB.
const PROMPT: usize = 100_000;
/// The longest prompt that is not an argument.
const TALK: usize = 4 * 1024 * 1024;
/// The most of the agent's words in bytes.
const WORDS: usize = 1024 * 1024;
/// How long the look at the hull, and the agent's word on its version, may take.
const LOOK: Duration = Duration::from_secs(10);
const VERSION: Duration = Duration::from_secs(30);
/// How long the agent gets to end by itself once it is asked to.
const GRACE: Duration = Duration::from_millis(500);
/// How often it is told what a session that works has asked of its model.
const TOLD: Duration = Duration::from_secs(1);
/// Where the exit answers inside a hull that has a network of its own.
const INNER_PORT: u16 = 47_931;

/// The one way out of a session.
enum Way {
    Model(Exit),
    /// To the vendor, whom the agent asks with its normal sign-in.
    Vendor(Tunnel, Login),
}

impl Way {
    /// The way out for `agent`, and the model it is to use.
    fn open(
        agent: Agent,
        sign_in: SignIn,
        (only, allowance): (Option<Only>, Allowance),
        (secret, socket): (String, Option<&Path>),
    ) -> Result<(Way, Option<String>), NotDone> {
        match sign_in {
            SignIn::Subscription(login) => {
                let tunnel = Tunnel::open(logins::hosts(agent), secret, socket).map_err(setup)?;
                let model = login.model().map(str::to_owned);
                Ok((Way::Vendor(tunnel, login), model))
            }
            SignIn::Model(access) => {
                let way = (agent.dialect(&access)?, only);
                let model = access.model.clone();
                let exit = Exit::open(access, way, allowance, secret, socket).map_err(setup)?;
                Ok((Way::Model(exit), Some(model)))
            }
        }
    }

    fn door(&self) -> &Door {
        match self {
            Way::Model(exit) => exit.door(),
            Way::Vendor(tunnel, _) => tunnel.door(),
        }
    }

    /// What was asked of the model; what goes to a vendor is encrypted, so nobody can count it.
    fn spent(&self) -> Spent {
        match self {
            Way::Model(exit) => exit.spent(),
            Way::Vendor(..) => Spent::default(),
        }
    }

    fn fault(&self) -> Option<Fault> {
        match self {
            Way::Model(exit) => exit.fault(),
            Way::Vendor(..) => None,
        }
    }
}

/// The port of `door` as the agent sees it.
pub(in crate::limited) fn port_of(door: &Door) -> u16 {
    match door {
        Door::Port(port) => *port,
        Door::Socket(_) => INNER_PORT,
    }
}

pub(super) struct Session<'a> {
    agent: Agent,
    cancel: &'a Cancel,
    until: Instant,
    project: PathBuf,
    program: PathBuf,
    launch: Launch,
    /// Before the folder, whose socket it closes.
    exit: Way,
    /// Before the folder as well, for the same reason.
    _tools: Option<ToolDoor>,
    /// What the agent writes into a database of the user's, gone with the session.
    _talk: Option<Talk>,
    folder: PrivateDir,
    hull: Hull,
    /// The port of the exit as the agent sees it, and its secret.
    port: u16,
    secret: String,
    /// The program that joins the port to the exit's socket, where the hull has a network of its own.
    joiner: Option<PathBuf>,
    works: Option<Works>,
    /// The prompt where it is no argument.
    talk: Option<Vec<u8>>,
    /// Whose this session's processes are, by which the tools know them.
    owner: String,
}

fn setup(error: impl std::fmt::Display) -> NotDone {
    NotDone::Setup(error.to_string())
}

/// `hull` with what the agent may use beside its own folders.
fn opened(hull: Hull, project: &PathBuf, works: Option<&Works>, login: Option<&Login>) -> Hull {
    let own = std::slice::from_ref(project);
    let hull = match works {
        Some(works) if !works.bare => hull.writes(own).writes(&works.writes),
        Some(works) => hull.reads(own).writes(&works.writes),
        None => hull.reads(own),
    };
    match login {
        Some(login) => login.opened(hull),
        None => hull,
    }
}

impl<'a> Session<'a> {
    pub(super) fn open(task: Task<'_>, cancel: &'a Cancel) -> Result<Session<'a>, NotDone> {
        let until = Instant::now() + task.time;
        let bare = task.works.as_ref().is_some_and(|works| works.bare);
        // With a tool of its own an agent could read its sign-in.
        if matches!(task.sign_in, SignIn::Subscription(_)) && !bare {
            return Err(NotDone::Subscription);
        }
        let most = if bare { TALK } else { PROMPT };
        if task.prompt.len() > most || task.prompt.contains('\0') {
            return Err(NotDone::PromptTooLong);
        }
        // An update that moves a link must not change the program between the look at its version and its start.
        let program = launch::native(&task.program).map_err(setup)?;
        let project = task.project.canonicalize().map_err(setup)?;
        // Sockets below it have to stay within 104 bytes on macOS.
        let folder = leftovers::folder().map_err(setup)?;
        let [home, temp] = ["home", "temp"].map(|name| folder.path().join(name));
        for inner in [&home, &temp] {
            std::fs::create_dir(inner).map_err(setup)?;
        }
        let joiner = joiner()?;
        let secret = random().map_err(setup)?;
        let socket = joiner.is_some().then(|| folder.path().join("m.sock"));
        let toolbox = task.works.as_ref().and_then(|works| works.tools.clone());
        let names = toolbox.as_ref().map(|tools| tools.names()).unwrap_or_default();
        let only = bare.then(|| Only::new(launch::TOOLS, &names));
        let at = (secret.clone(), socket.as_deref());
        let (exit, model) = Way::open(task.agent, task.sign_in, (only, task.allowance), at)?;
        let login = match &exit {
            Way::Vendor(_, login) => Some(login),
            Way::Model(_) => None,
        };
        let talk = login
            .map(|login| login.talk(&program))
            .transpose()
            .map_err(setup)?
            .flatten();
        let port = port_of(exit.door());
        let password = random().map_err(setup)?;
        let serves = task.agent == Agent::OpenCode && joiner.is_none();
        let own = serves.then(free_port).transpose().map_err(setup)?;
        let owner = random().map_err(setup)?;
        let tools = folder.path().join("t.sock");
        let door = toolbox
            .map(|toolbox| toolbox::open(&tools, owner.clone(), toolbox))
            .transpose()
            .map_err(setup)?;
        let bridge = bridge(joiner.as_deref(), &tools).map_err(setup)?;
        let place = Place {
            program: &program,
            home: &home,
            temp: &temp,
            project: &project,
            prompt: (!bare).then_some(task.prompt),
            model: model.as_deref(),
            login,
            talk: talk.as_ref().map(|talk| talk.id.as_str()),
            port,
            secret: &secret,
            own: own.map(|port| (port, password.as_str())),
            tools: door.as_ref().map(|_| Tools {
                bridge: &bridge,
                names: &names,
            }),
            bare,
        };
        let launch = launch::prepare(task.agent, &place).map_err(setup)?;
        let mut parts = launch::parts(&program).map_err(setup)?;
        parts.extend(joiner.clone());
        parts.extend(task.works.iter().flat_map(|works| works.reads.iter().cloned()));
        let ports: Vec<u16> = [port].into_iter().chain(own).collect();
        let hull = Hull::new(&parts, &home, &temp);
        let hull = opened(hull, &project, task.works.as_ref(), login);
        let hull = match &door {
            Some(_) => hull.sockets(std::slice::from_ref(&tools)),
            None => hull,
        };
        let hull = hull
            .hides(&task.hides)
            .fixed(&launch.fixed)
            .sockets(socket.as_slice())
            .ports(&ports);
        Ok(Session {
            agent: task.agent,
            cancel,
            until,
            project,
            program,
            launch,
            exit,
            folder,
            hull,
            port,
            secret,
            joiner,
            works: task.works,
            talk: bare.then(|| task.prompt.as_bytes().to_vec()),
            owner,
            _tools: door,
            _talk: talk,
        })
    }

    pub(super) fn run(self) -> Ended {
        let words = self
            .look()
            .and_then(|()| self.known_version())
            .and_then(|()| self.answer());
        Ended {
            words,
            spent: self.exit.spent(),
        }
    }

    /// `program` with `args` in the hull, with the exit's port open where the hull has to open it itself.
    fn command(&self, program: &Path, args: &[String]) -> io::Result<Command> {
        let (Some(joiner), Door::Socket(socket)) = (&self.joiner, self.exit.door()) else {
            let mut command = self.hull.command(program, &self.project)?;
            command.args(args);
            return Ok(command);
        };
        let mut command = self.hull.command(joiner, &self.project)?;
        command
            .arg(inside::JOIN)
            .arg(self.port.to_string())
            .arg(socket)
            .arg(program)
            .args(args);
        Ok(command)
    }

    /// Runs `command` to its end, which is also that of everything it started.
    fn finished(&self, command: Command, time: Duration, label: &str) -> Result<Finished, Failure> {
        self.finished_with(command, None, time, label)
    }

    /// [`Self::finished`] of a program that reads `input`.
    fn finished_with(
        &self,
        mut command: Command,
        input: Option<Vec<u8>>,
        time: Duration,
        label: &str,
    ) -> Result<Finished, Failure> {
        command
            .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env(ide_process::OWNER, &self.owner);
        let supervisor = Supervisor::global();
        let spawned = supervisor
            .spawn_awaited(command, Kind::Agent, label)
            .map_err(Failure::Start)?;
        let run = Run {
            supervisor,
            limits: Limits {
                deadline: time.min(self.until.saturating_duration_since(Instant::now())),
                stdout: WORDS,
                stderr: 16 * 1024,
            },
            cancel: Some(self.cancel),
        };
        let finished = run.serve(
            Started {
                id: spawned.id,
                group: Some(spawned.pid),
                stdin: spawned.stdin,
                stdout: spawned.stdout,
                stderr: spawned.stderr,
            },
            input,
        );
        if let Ok(group) = i32::try_from(spawned.pid)
            && ide_core::system::group_exists(group)
        {
            ide_core::system::signal_group(group, libc::SIGKILL);
        }
        // What left the group is known to the supervisor alone.
        supervisor.stop(spawned.id, GRACE);
        finished
    }

    /// Has a small program look at the hull from inside, in place of the agent.
    fn look(&self) -> Result<(), NotDone> {
        let secret = self.folder.path().join("outside");
        std::fs::File::create_new(&secret).map_err(setup)?;
        let socket = self.folder.path().join("o.sock");
        let _socket = UnixListener::bind(&socket).map_err(setup)?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(setup)?;
        let port = listener.local_addr().map_err(setup)?.port();
        let mut args = if self.joiner.is_some() {
            vec![inside::LOOK.to_owned()]
        } else {
            ["-c", inside::LOOK_SCRIPT, "look"].map(str::to_owned).to_vec()
        };
        for path in [&self.project, &secret] {
            args.push(
                path.to_str()
                    .ok_or_else(|| setup("a folder has no readable name"))?
                    .to_owned(),
            );
        }
        args.push(port.to_string());
        args.push(socket.to_string_lossy().into_owned());
        args.push(self.port.to_string());
        let program = self.joiner.as_deref().unwrap_or(Path::new("/bin/sh"));
        let mut command = self
            .command(program, &args)
            .map_err(|_| NotDone::Hull(Leak::NotStarted))?;
        command.env(inside::SECRET, &self.secret);
        let finished = self.finished(command, LOOK, "hull");
        let code = match finished {
            Ok(finished) => match finished.ending {
                ide_process::Ending::Code(code) => Finding::of(code),
                _ => None,
            },
            Err(Failure::Cancelled) => return Err(NotDone::Cancelled),
            Err(_) if Instant::now() >= self.until => return Err(NotDone::TimeOver),
            Err(_) => None,
        };
        Err(NotDone::Hull(match code {
            Some(Finding::Holds) => return Ok(()),
            Some(Finding::ProjectUnreadable) => Leak::ProjectUnreadable,
            Some(Finding::FilesOpen) => Leak::FilesOpen,
            Some(Finding::NetworkOpen) => Leak::NetworkOpen,
            Some(Finding::ExitSilent) => Leak::ExitSilent,
            None => Leak::NotStarted,
        }))
    }

    /// Asks the agent, in its hull, for its version and refuses any that was not measured.
    fn known_version(&self) -> Result<(), NotDone> {
        let mut command = self.command(&self.program, &["--version".to_owned()]).map_err(setup)?;
        command.envs(self.launch.env.iter().map(|(name, value)| (name, value)));
        let finished = match self.finished(command, VERSION, self.agent.name()) {
            Ok(finished) => finished,
            Err(Failure::Cancelled) => return Err(NotDone::Cancelled),
            Err(Failure::Start(error)) => return Err(setup(error)),
            Err(_) if Instant::now() >= self.until => return Err(NotDone::TimeOver),
            Err(_) => return Err(self.unknown(String::new())),
        };
        if !finished.succeeded() {
            return Err(self.unknown(String::new()));
        }
        self.agent.measured(&String::from_utf8_lossy(&finished.stdout))
    }

    fn unknown(&self, found: String) -> NotDone {
        NotDone::Version {
            agent: self.agent,
            found,
        }
    }

    /// Runs `work` while what the session asks of its model is told as it grows.
    fn watched<T>(&self, work: impl FnOnce() -> T) -> T {
        let Some(works) = &self.works else {
            return work();
        };
        let exit = &self.exit;
        std::thread::scope(|scope| {
            let (over, ends) = std::sync::mpsc::channel::<()>();
            scope.spawn(move || {
                let mut told = exit.spent();
                loop {
                    let goes_on = ends.recv_timeout(TOLD) == Err(RecvTimeoutError::Timeout);
                    let spent = exit.spent();
                    if spent != told {
                        (works.spent)(spent);
                        told = spent;
                    }
                    if !goes_on {
                        return;
                    }
                }
            });
            let done = work();
            drop(over);
            done
        })
    }

    fn answer(&self) -> Result<String, NotDone> {
        let mut command = self.command(&self.launch.program, &self.launch.args).map_err(setup)?;
        let given = self.works.iter().flat_map(|works| &works.env);
        command
            .envs(given.map(|(name, value)| (name, value)))
            .envs(self.launch.env.iter().map(|(name, value)| (name, value)))
            .env("NO_COLOR", "1");
        let run = || self.finished_with(command, self.talk.clone(), Duration::MAX, self.agent.name());
        let finished = match self.watched(run) {
            Ok(finished) => finished,
            Err(Failure::Cancelled) => return Err(NotDone::Cancelled),
            Err(Failure::Timeout) => return Err(NotDone::TimeOver),
            Err(Failure::Start(error)) => return Err(setup(error)),
            Err(error) => return Err(NotDone::Agent(error.to_string())),
        };
        let shown = |c: &char| !c.is_control() || matches!(c, '\n' | '\t');
        let words: String = String::from_utf8_lossy(&finished.stdout)
            .chars()
            .filter(shown)
            .collect();
        let words = words.trim();
        let fault = self.exit.fault();
        if fault != Some(Fault::Allowance) && finished.succeeded() && !words.is_empty() {
            return Ok(words.to_owned());
        }
        if let Some(fault) = fault {
            return Err(NotDone::Model(fault));
        }
        let said = if finished.stderr.text.trim().is_empty() {
            words
        } else {
            &finished.stderr.text
        };
        // The end says what went wrong.
        let skipped = said.chars().count().saturating_sub(400);
        Err(NotDone::Agent(plain(
            &said.chars().skip(skipped).collect::<String>(),
            400,
        )))
    }
}

/// The first word of `said` that is a version in three numbers.
pub(super) fn version(said: &str) -> Option<String> {
    let is_number = |part: &str| !part.is_empty() && part.len() <= 9 && part.bytes().all(|b| b.is_ascii_digit());
    let is_version = |word: &&str| word.split('.').count() == 3 && word.split('.').all(is_number);
    let words = said
        .split_whitespace()
        .map(|word| word.strip_prefix('v').unwrap_or(word));
    words.into_iter().find(is_version).map(str::to_owned)
}

/// What the agent starts in its hull to reach its tools at `socket`: a program of the system where there is one.
fn bridge(joiner: Option<&Path>, socket: &Path) -> io::Result<Vec<String>> {
    let text = |path: &Path| {
        let text = path.to_str().map(str::to_owned);
        text.ok_or_else(|| io::Error::other("a folder has no readable name"))
    };
    let (program, command) = joiner.map_or((Path::new("/usr/bin/nc"), "-U"), |joiner| (joiner, inside::TOOLS));
    Ok(vec![text(program)?, command.to_owned(), text(socket)?])
}

/// A port nobody listens at.
pub(in crate::limited) fn free_port() -> io::Result<u16> {
    Ok(TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr()?.port())
}

/// The program that has the commands of [`inside`], which only a hull under Linux needs.
pub(in crate::limited) fn joiner() -> Result<Option<PathBuf>, NotDone> {
    if !cfg!(target_os = "linux") {
        return Ok(None);
    }
    let own = std::env::current_exe().map_err(setup)?;
    // A test runs from target/<profile>/deps, beside which the program lies.
    let built = own.ancestors().nth(2).map(|folder| folder.join("ide-server"));
    let candidates = [Some(own), built.filter(|_| cfg!(test))];
    let found = candidates
        .into_iter()
        .flatten()
        .find(|program| inside::has_commands(program));
    found
        .map(Some)
        .ok_or_else(|| setup("this server's own program is gone"))
}
