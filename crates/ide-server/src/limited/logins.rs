//! The subscriptions the central agent can work with (docs/phase-42.md, E651). Each agent signs in by itself, in a hull
//! of its own, and keeps that sign-in in a folder no other session sees; the server never reads it. It is another one
//! than that of the user's threads, as renewing a copy would sign those out.

use std::fs::File;
use std::io::{self, IsTerminal};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_core::Cancel;
use ide_process::sandbox::Hull;
use ide_process::{Ending, Kind, Supervisor};
use rustix::process::Pid;
use rustix::termios::{self, OptionalActions, SpecialCodeIndex, Termios};
use serde_json::Value;

use super::agents::{Agent, launch, session};
use super::exit::Door;
use super::exit::tunnel::Tunnel;
use super::leftovers;
use crate::models::SUBSCRIPTION;
use crate::tool_proofs::random;

/// `limited-sign-in <agent> <program> <folder>`, which the user runs in a terminal.
pub const COMMAND: &str = "limited-sign-in";
/// Lies beside a sign-in that went through, as each agent keeps its own in another way.
const MARK: &str = "signed-in";
/// How often a session that waits for another one sees whether it was stopped.
const LOOK: Duration = Duration::from_millis(200);
/// How long an agent that could not be shown in the terminal gets to end by itself.
const GRACE: Duration = Duration::from_millis(500);

/// The tables of OpenCode's database that stay; the others hold what was read and said.
const KEPT_TABLES: [&str; 5] = ["credential", "account", "account_state", "control_account", "migration"];

/// The hosts `agent` speaks to with a subscription: its model, and where the sign-in is renewed.
pub(super) fn hosts(agent: Agent) -> &'static [&'static str] {
    match agent {
        Agent::Claude => &["api.anthropic.com", "platform.claude.com", "claude.ai"],
        Agent::Codex | Agent::OpenCode => &["chatgpt.com", "auth.openai.com"],
    }
}

/// What an agent leaves in its folder that is its sign-in, or says nothing of the user.
fn kept(agent: Agent) -> &'static [&'static str] {
    match agent {
        Agent::Claude => &[".credentials.json", ".claude.json"],
        Agent::Codex => &["auth.json", "models_cache.json"],
        Agent::OpenCode => &["opencode"],
    }
}

/// The lock of the subscription in `folder`, which lies beside it: the agent cannot change it there, and whoever waits
/// for it still waits for the same one after the folder is gone.
fn lock_of(folder: &Path) -> PathBuf {
    folder.with_extension("lock")
}

/// The subscriptions kept beside the folder of the server's connectors.
#[derive(Debug, Clone)]
pub(crate) struct Logins(PathBuf);

impl Logins {
    pub(crate) fn beside(connectors: &Path) -> Logins {
        Logins::at(connectors.with_file_name(ide_core::paths::SIGN_INS))
    }

    /// Those in `folder` itself.
    pub(crate) fn at(folder: PathBuf) -> Logins {
        Logins(folder)
    }

    /// The folder all of them lie in, which nothing but their own sessions may see.
    pub(crate) fn root(&self) -> &Path {
        &self.0
    }

    /// Makes that folder, from which on orders keep out of it.
    pub(crate) fn begin(&self) -> io::Result<()> {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.0)
    }

    /// Clears what sessions left that a server had as it crashed.
    pub(crate) fn sweep(&self) {
        for agent in [Agent::Claude, Agent::Codex, Agent::OpenCode] {
            let folder = self.folder(agent);
            if !folder.exists() {
                continue;
            }
            // Whoever has the lock clears it as well.
            let swept = match ide_core::file_lock::take(&lock_of(&folder), Duration::ZERO) {
                Ok(_lock) => sweep(agent, &folder),
                Err(error) if error.kind() == io::ErrorKind::TimedOut => Ok(()),
                Err(error) => Err(error),
            };
            if let Err(error) = swept {
                ide_core::diag::report("clearing what a session left beside a sign-in", error);
            }
        }
    }

    fn folder(&self, agent: Agent) -> PathBuf {
        self.0.join(agent.command())
    }

    pub(crate) fn has(&self, agent: Agent) -> bool {
        self.folder(agent).join(MARK).is_file()
    }

    /// The models of the subscription of `agent`, by id and name: first the one its vendor picks.
    pub(crate) fn models(&self, agent: Agent) -> Vec<(String, String)> {
        if !self.has(agent) {
            return Vec::new();
        }
        let named: Vec<String> = match agent {
            Agent::Claude => ["opus", "sonnet", "haiku"].map(str::to_owned).into(),
            Agent::Codex => codex_models(&self.folder(agent)),
            Agent::OpenCode => Vec::new(),
        };
        let id = |model: &str| format!("{SUBSCRIPTION}{}/{model}", agent.command());
        let first = (id(""), String::new());
        std::iter::once(first)
            .chain(named.into_iter().map(|model| (id(&model), model)))
            .collect()
    }

    /// The subscription the model `id` names, for `agent` alone; none where `id` is a model of the server.
    pub(crate) fn chosen(&self, agent: Agent, id: &str) -> Option<Chosen> {
        let model = id
            .strip_prefix(SUBSCRIPTION)?
            .strip_prefix(agent.command())?
            .strip_prefix('/')?;
        let is_plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.".contains(&b);
        let is_model = model.bytes().all(is_plain) && !model.starts_with('-');
        (is_model && self.has(agent)).then(|| Chosen {
            agent,
            folder: self.folder(agent),
            model: Some(model.to_owned()).filter(|model| !model.is_empty()),
        })
    }

    /// The line with which the user signs `agent` in, whose program is `program`.
    pub(crate) fn line(&self, agent: Agent, program: &Path) -> io::Result<String> {
        let server = std::env::current_exe()?;
        let words = [
            server.to_string_lossy(),
            COMMAND.into(),
            agent.command().into(),
            program.to_string_lossy(),
            self.folder(agent).to_string_lossy().into_owned().into(),
        ];
        Ok(words
            .map(|word| ide_core::shell_quote::quote_any_shell(&word))
            .join(" "))
    }

    /// Forgets the subscription of `agent`, once no session works with it.
    pub(crate) fn forget(&self, agent: Agent) -> io::Result<()> {
        let folder = self.folder(agent);
        if !folder.exists() {
            return Ok(());
        }
        let _lock = ide_core::file_lock::take(&lock_of(&folder), Duration::from_secs(5))?;
        std::fs::remove_dir_all(&folder)
    }
}

/// What the plan offers, as Codex wrote it down when it last asked.
fn codex_models(folder: &Path) -> Vec<String> {
    let read = ide_core::atomic_write::read_json::<Value>(&folder.join("models_cache.json"));
    let cache = read.unwrap_or_else(|error| {
        ide_core::diag::report("reading the models of a subscription", error);
        None
    });
    let models = cache.as_ref().and_then(|cache| cache["models"].as_array());
    let shown = models
        .into_iter()
        .flatten()
        .filter(|model| model["visibility"] == "list");
    shown
        .filter_map(|model| model["slug"].as_str().map(str::to_owned))
        .collect()
}

/// A subscription somebody chose, not yet in use.
#[derive(Debug, Clone)]
pub(crate) struct Chosen {
    agent: Agent,
    folder: PathBuf,
    model: Option<String>,
}

impl Chosen {
    /// Takes it for one session, waiting for the one that has it until `cancel`.
    pub(crate) fn taken(self, cancel: &Cancel) -> io::Result<Login> {
        let lock = lock_of(&self.folder);
        loop {
            match ide_core::file_lock::take(&lock, LOOK) {
                Ok(lock) => {
                    // The user may have signed it out while this waited.
                    if !self.folder.join(MARK).is_file() {
                        let why = splat_i18n::tf("{} ist nicht mit einem Abo angemeldet.", &[self.agent.name()]);
                        return Err(io::Error::new(io::ErrorKind::NotFound, why));
                    }
                    let login = Login {
                        chosen: self,
                        _lock: lock,
                    };
                    login.sweep()?;
                    return Ok(login);
                }
                Err(error) if error.kind() == io::ErrorKind::TimedOut && !cancel.is_cancelled() => {}
                Err(error) => return Err(error),
            }
        }
    }
}

/// A subscription in use by one session. What the agent wrote down beside its sign-in goes with it.
#[derive(Debug)]
pub(crate) struct Login {
    chosen: Chosen,
    _lock: File,
}

impl Login {
    pub(super) fn folder(&self) -> &Path {
        &self.chosen.folder
    }

    pub(super) fn model(&self) -> Option<&str> {
        self.chosen.model.as_deref()
    }

    fn sweep(&self) -> io::Result<()> {
        sweep(self.chosen.agent, &self.chosen.folder)
    }
}

/// Leaves of `folder` only the sign-in of `agent`. The agent wrote what lies there, so no link of it is followed: this
/// runs with the rights of the server.
fn sweep(agent: Agent, folder: &Path) -> io::Result<()> {
    clear(folder, |name| name == MARK || kept(agent).contains(&name))?;
    if agent == Agent::OpenCode {
        let data = folder.join("opencode");
        if !data.is_dir() {
            return Ok(());
        }
        clear(&data, |name| name.starts_with("opencode.db") || name == "auth.json")?;
        let file = data.join("opencode.db");
        if file.is_file() {
            forget_talk(&file).map_err(io::Error::other)?;
        }
    }
    Ok(())
}

impl Drop for Login {
    fn drop(&mut self) {
        if let Err(error) = self.sweep() {
            ide_core::diag::report("clearing what an agent wrote down beside its sign-in", error);
        }
    }
}

/// Removes what lies in `folder` but for the names that `stay`, and every link.
fn clear(folder: &Path, stay: impl Fn(&str) -> bool) -> io::Result<()> {
    for path in ide_core::atomic_write::entries(folder)? {
        let name = path.file_name().and_then(|name| name.to_str());
        if name.is_some_and(&stay) && !path.is_symlink() {
            continue;
        }
        if path.is_dir() && !path.is_symlink() {
            std::fs::remove_dir_all(&path)?;
        } else {
            std::fs::remove_file(&path)?;
        }
    }
    Ok(())
}

/// Empties every table of OpenCode's database `file` but those of its sign-in, and the space they took.
fn forget_talk(file: &Path) -> rusqlite::Result<()> {
    let database = rusqlite::Connection::open(file)?;
    database.pragma_update(None, "trusted_schema", false)?;
    database.busy_timeout(Duration::from_secs(5))?;
    database.pragma_update(None, "foreign_keys", false)?;
    let mut tables =
        database.prepare("SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")?;
    let tables: Vec<String> = tables
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for table in tables.iter().filter(|table| !KEPT_TABLES.contains(&table.as_str())) {
        database.execute(&format!("DELETE FROM \"{}\"", table.replace('"', "\"\"")), [])?;
    }
    database.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")
}

/// Signs the agent `args` name in, in the terminal this runs in, and gives the exit code.
pub fn sign_in(args: &[String]) -> io::Result<i32> {
    let [agent, program, folder] = args else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let agent = Agent::of(agent).ok_or(io::ErrorKind::InvalidInput)?;
    let folder = PathBuf::from(folder);
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder)?;
    let lock = ide_core::file_lock::take(&lock_of(&folder), Duration::from_secs(5));
    let _lock = lock.map_err(|error| match error.kind() {
        io::ErrorKind::TimedOut => io::Error::other(format!(
            "{} is answering or being signed in elsewhere; end that and try again",
            agent.name()
        )),
        _ => error,
    })?;
    let private = leftovers::folder()?;
    let [home, temp] = ["home", "temp"].map(|name| private.path().join(name));
    for inner in [&home, &temp] {
        std::fs::create_dir(inner)?;
    }
    let joiner = session::joiner().map_err(|why| io::Error::other(why.to_string()))?;
    let socket = joiner.is_some().then(|| private.path().join("m.sock"));
    let secret = random()?;
    let tunnel = Tunnel::open(hosts(agent), secret.clone(), socket.as_deref())?;
    let own = (agent == Agent::OpenCode && joiner.is_none())
        .then(session::free_port)
        .transpose()?;
    let program = launch::native(Path::new(program))?;
    let port = session::port_of(tunnel.door());
    let start = launch::signing_in(agent, (&program, &folder, &temp), (port, &secret), own)?;
    let mut parts = launch::parts(&program)?;
    parts.extend(joiner.clone());
    let ports: Vec<u16> = std::iter::once(port).chain(own).collect();
    let hull = Hull::new(&parts, &home, &temp)
        .writes(std::slice::from_ref(&folder))
        .sockets(socket.as_slice())
        .ports(&ports);
    let mut command = match (&joiner, tunnel.door()) {
        (Some(joiner), Door::Socket(socket)) => {
            let mut command = hull.command(joiner, &home)?;
            command
                .arg(super::inside::JOIN)
                .arg(port.to_string())
                .arg(socket)
                .arg(&start.program);
            command
        }
        _ => hull.command(&start.program, &home)?,
    };
    command
        .args(&start.args)
        .envs(start.env.iter().map(|(name, value)| (name, value)))
        .env(
            "TERM",
            std::env::var_os("TERM").unwrap_or_else(|| "xterm-256color".into()),
        );
    let supervisor = Supervisor::global();
    let spawned = supervisor.spawn_awaited(command, Kind::Agent, agent.name())?;
    let group = i32::try_from(spawned.pid).map_err(io::Error::other)?;
    let lent = Lent::to(group).inspect_err(|_| supervisor.stop(spawned.id, GRACE))?;
    ide_core::system::signal_group(group, libc::SIGCONT);
    let code = loop {
        match supervisor.wait(spawned.id, Duration::from_secs(1)) {
            // Nobody could let one go on that stopped itself, as this program stays in front for the shell.
            None if ide_core::system::status(spawned.pid).is_some_and(|status| status.stopped) => {
                ide_core::system::signal_group(group, libc::SIGCONT);
            }
            None => {}
            Some(Ending::Code(code)) => break code,
            Some(_) => break 1,
        }
    };
    drop(lent);
    sweep(agent, &folder)?;
    if code == 0 {
        ide_core::atomic_write::write_private(&folder.join(MARK), b"")?;
    }
    Ok(code)
}

/// The terminal this runs in while the agent has it. This process gets it back as it was once this is dropped, without
/// which nothing after it in a script could use it.
struct Lent(Option<Termios>);

impl Lent {
    /// Puts `group` in front, as only that group reads what the user types.
    fn to(group: i32) -> io::Result<Lent> {
        let front = Pid::from_raw(group).filter(|_| io::stdin().is_terminal());
        let Some(front) = front else { return Ok(Lent(None)) };
        let before = termios::tcgetattr(io::stdin())?;
        let lent = Lent(Some(before.clone()));
        // The shell waits for this process, so it would not offer to go on with an agent Ctrl-Z stopped.
        let mut without = before;
        without.special_codes[SpecialCodeIndex::VSUSP] = libc::_POSIX_VDISABLE;
        termios::tcsetattr(io::stdin(), OptionalActions::Now, &without)?;
        termios::tcsetpgrp(io::stdin(), front)?;
        Ok(lent)
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        let Some(before) = &self.0 else { return };
        ide_core::system::reach_for_terminal_from_behind();
        let back = termios::tcsetpgrp(io::stdin(), rustix::process::getpgrp())
            .and_then(|()| termios::tcsetattr(io::stdin(), OptionalActions::Now, before));
        if let Err(error) = back {
            ide_core::diag::report("taking the terminal back from an agent", error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed_in(name: &str, agent: Agent) -> (ide_core::testing::Scratch, Logins) {
        let dir = ide_core::testing::scratch(name);
        let logins = Logins::beside(&dir.join("connectors"));
        assert!(!logins.has(agent) && logins.models(agent).is_empty());
        let folder = logins.folder(agent);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(MARK), "").unwrap();
        (dir, logins)
    }

    #[test]
    fn a_subscription_is_offered_to_its_own_agent_once_it_is_signed_in() {
        let (_dir, logins) = signed_in("logins-offered", Agent::Codex);
        let cache = r#"{"models":[{"slug":"gpt-a","visibility":"list"},{"slug":"gpt-b","visibility":"hide"}]}"#;
        std::fs::write(logins.folder(Agent::Codex).join("models_cache.json"), cache).unwrap();
        let models = logins.models(Agent::Codex);
        let ids: Vec<&str> = models.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["subscription/codex/", "subscription/codex/gpt-a"]);
        let chosen = logins.chosen(Agent::Codex, ids[1]).unwrap();
        assert_eq!(chosen.model.as_deref(), Some("gpt-a"));
        assert!(logins.chosen(Agent::Codex, ids[0]).unwrap().model.is_none());
        for (agent, id) in [
            (Agent::Claude, ids[1]),
            (Agent::Codex, "gpt-a"),
            (Agent::Codex, "subscription/codex/--config"),
            (Agent::Codex, "subscription/codex/a b"),
        ] {
            assert!(logins.chosen(agent, id).is_none(), "{id}");
        }
        logins.forget(Agent::Codex).unwrap();
        assert!(!logins.has(Agent::Codex));
    }

    #[test]
    fn only_the_sign_in_outlives_a_session() {
        let (_dir, logins) = signed_in("logins-swept", Agent::Claude);
        let folder = logins.folder(Agent::Claude);
        let chosen = logins.chosen(Agent::Claude, "subscription/claude/").unwrap();
        let login = chosen.clone().taken(&Cancel::new()).unwrap();
        std::fs::write(folder.join(".credentials.json"), "mine").unwrap();
        std::fs::create_dir_all(folder.join("projects/x")).unwrap();
        std::fs::write(folder.join("projects/x/talk.jsonl"), "private").unwrap();
        std::fs::write(folder.join("history.jsonl"), "private").unwrap();
        let stopped = Cancel::new();
        stopped.cancel();
        assert!(chosen.taken(&stopped).is_err(), "one session at a time");
        drop(login);
        assert!(folder.join(".credentials.json").is_file() && logins.has(Agent::Claude));
        assert!(!folder.join("projects").exists() && !folder.join("history.jsonl").exists());
    }

    #[test]
    fn a_session_that_waited_does_not_work_with_what_was_signed_out_meanwhile() {
        let (_dir, logins) = signed_in("logins-waited", Agent::Codex);
        let waits = logins.chosen(Agent::Codex, "subscription/codex/").unwrap();
        let login = waits.clone().taken(&Cancel::new()).unwrap();
        let waiting = std::thread::spawn(move || waits.taken(&Cancel::new()).map(drop));
        std::thread::sleep(LOOK);
        std::fs::remove_dir_all(login.folder()).unwrap();
        drop(login);
        assert_eq!(waiting.join().unwrap().unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(!logins.folder(Agent::Codex).exists());
    }

    #[test]
    fn what_a_crash_left_goes_and_no_link_of_an_agent_is_followed() {
        let (dir, logins) = signed_in("logins-crashed", Agent::OpenCode);
        let folder = logins.folder(Agent::OpenCode);
        std::fs::write(folder.join("history.jsonl"), "private").unwrap();
        let others = dir.join("others");
        std::fs::create_dir(&others).unwrap();
        std::fs::write(others.join("mine"), "stays").unwrap();
        std::os::unix::fs::symlink(&others, folder.join("opencode")).unwrap();
        logins.sweep();
        assert!(!folder.join("history.jsonl").exists() && !folder.join("opencode").is_symlink());
        assert!(others.join("mine").is_file() && logins.has(Agent::OpenCode));
    }

    #[test]
    fn opencodes_database_keeps_its_sign_in_and_forgets_the_talk() {
        let (_dir, logins) = signed_in("logins-database", Agent::OpenCode);
        let data = logins.folder(Agent::OpenCode).join("opencode");
        std::fs::create_dir_all(&data).unwrap();
        let file = data.join("opencode.db");
        let made = "CREATE TABLE credential(v); CREATE TABLE session_message(v);
            INSERT INTO credential VALUES ('token'); INSERT INTO session_message VALUES ('a private word');";
        rusqlite::Connection::open(&file).unwrap().execute_batch(made).unwrap();
        let chosen = logins.chosen(Agent::OpenCode, "subscription/opencode/").unwrap();
        drop(chosen.taken(&Cancel::new()).unwrap());
        let bytes = std::fs::read(&file).unwrap();
        let holds = |word: &str| bytes.windows(word.len()).any(|part| part == word.as_bytes());
        assert!(holds("token") && !holds("a private word"));
    }
}
