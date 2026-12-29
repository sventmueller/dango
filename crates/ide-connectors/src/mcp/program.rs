//! MCP servers that are programs on this machine: one process per connection, started with its first use and ended
//! after ten minutes without one. A message is a line of JSON on its standard input or output.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_core::LockRepairing;
use ide_process::{ProcessId, Supervisor};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Value, json};

use super::{Era, Failure, Listed, Outcome, Peer, agreed, all_tools, answer, message, opening};
use crate::wire::Program;

const IDLE: Duration = Duration::from_secs(600);
/// How long a program may take to read a request and answer it, which includes what `npx` downloads before the first
/// start.
const SILENCE: Duration = Duration::from_secs(120);
const GRACE: Duration = Duration::from_secs(2);
/// The longest line that is read.
const LONGEST: u64 = 16 * 1024 * 1024;
/// How many lines of a program wait to be read at most, and how many bytes they have together.
const WAITING: usize = 100;
const WAITING_BYTES: usize = 32 * 1024 * 1024;

/// What is reported where a holder of the lock panicked. An entry goes in or out in one step, so none is half there.
const PROGRAMS: &str = "the running MCP programs";
const USED: &str = "when an MCP program was last used";

/// The variables a program starts with, before its own.
pub type Environment = Box<dyn Fn() -> Vec<(String, String)> + Send + Sync>;

/// The programs of this server's connections.
pub(crate) struct Programs {
    environment: Environment,
    running: Arc<Mutex<HashMap<String, Arc<Running>>>>,
    silence: Duration,
}

pub(crate) struct Running {
    id: ProcessId,
    talk: Mutex<Talk>,
    used: Mutex<Instant>,
    ended: Arc<AtomicBool>,
}

/// A line for the program, and who hears whether it took it.
type Line = (String, SyncSender<std::io::Result<()>>);

struct Talk {
    id: ProcessId,
    ended: Arc<AtomicBool>,
    silence: Duration,
    input: SyncSender<Line>,
    lines: Receiver<Vec<u8>>,
    /// The bytes that wait in `lines`.
    waiting: Arc<AtomicUsize>,
    next: u64,
    era: Option<Era>,
}

impl Programs {
    pub(crate) fn new(environment: Environment) -> Programs {
        Programs {
            environment,
            running: Arc::default(),
            silence: SILENCE,
        }
    }

    /// The program of the connection `id`, started where it does not run.
    pub(crate) fn of(
        &self,
        id: &str,
        program: &Program,
        variables: &BTreeMap<String, String>,
    ) -> Result<Arc<Running>, Failure> {
        let mut running = self.running.lock_repairing(PROGRAMS, |_| {});
        if let Some(found) = running.get(id).filter(|found| !found.ended.load(Ordering::Acquire)) {
            found.touch();
            return Ok(Arc::clone(found));
        }
        let started = Arc::new(self.start(program, variables)?);
        running.insert(id.to_owned(), Arc::clone(&started));
        drop(running);
        self.watch(id, &started);
        Ok(started)
    }

    /// Ends the program of the connection `id`, as its variables changed or it is gone.
    pub(crate) fn end(&self, id: &str) {
        if let Some(running) = self.running.lock_repairing(PROGRAMS, |_| {}).remove(id) {
            Supervisor::global().stop(running.id, GRACE);
        }
    }

    fn start(&self, program: &Program, variables: &BTreeMap<String, String>) -> Result<Running, Failure> {
        let mut command = Command::new(&program.command);
        command
            .args(&program.args)
            .env_clear()
            .envs((self.environment)())
            .envs(variables)
            .current_dir(ide_core::paths::home())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let label = format!("MCP {}", program.command);
        let spawned = Supervisor::global().spawn(command, ide_process::Kind::Tool, label);
        let not_started = |why: String| Failure::NotSent(format!("{} did not start: {why}", program.command));
        let spawned = spawned.map_err(|error| not_started(error.to_string()))?;
        let (Some(input), Some(output)) = (spawned.stdin, spawned.stdout) else {
            return Err(not_started("it has no pipes".into()));
        };
        let id = spawned.id;
        let (send, lines) = sync_channel(WAITING);
        let (ended, waiting) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
        let (theirs, unread) = (Arc::clone(&ended), Arc::clone(&waiting));
        let listening = ide_core::thread::detach("mcp-program", move || {
            let heard = listen(output, &send, &unread);
            theirs.store(true, Ordering::Release);
            if heard == Heard::TooMuch {
                ide_core::diag::report("listening to an MCP program", "it says more than anybody asked for");
                Supervisor::global().stop(id, GRACE);
            }
        });
        let (say, said) = sync_channel(1);
        // A program that reads nothing holds up this thread alone.
        let telling = ide_core::thread::detach("mcp-program-input", move || tell(input, &said));
        if listening.is_err() || telling.is_err() {
            Supervisor::global().stop(id, GRACE);
            return Err(not_started("no thread could be started".into()));
        }
        Ok(Running {
            id,
            talk: Mutex::new(Talk {
                id,
                ended: Arc::clone(&ended),
                silence: self.silence,
                input: say,
                lines,
                waiting,
                next: 1,
                era: None,
            }),
            used: Mutex::new(Instant::now()),
            ended,
        })
    }

    /// Ends the program once nobody used it for a while, and forgets it once it ended.
    fn watch(&self, id: &str, started: &Arc<Running>) {
        let (id, started, running) = (id.to_owned(), Arc::clone(started), Arc::clone(&self.running));
        let watched = ide_core::thread::detach("mcp-program-idle", move || {
            while Supervisor::global().wait(started.id, IDLE / 10).is_none() {
                let mut running = running.lock_repairing(PROGRAMS, |_| {});
                let is_idle = started.talk.try_lock().is_ok()
                    && started
                        .used
                        .lock_repairing(USED, |used| *used = Instant::now())
                        .elapsed()
                        >= IDLE;
                if is_idle {
                    running.retain(|_, kept| !Arc::ptr_eq(kept, &started));
                    Supervisor::global().stop(started.id, GRACE);
                    return;
                }
            }
            let mut running = running.lock_repairing(PROGRAMS, |_| {});
            if running.get(&id).is_some_and(|kept| Arc::ptr_eq(kept, &started)) {
                running.remove(&id);
            }
        });
        if watched.is_err() {
            ide_core::diag::report("watching an MCP program", "no thread could be started");
        }
    }
}

impl Drop for Programs {
    fn drop(&mut self) {
        for running in self.running.lock_repairing(PROGRAMS, |_| {}).values() {
            Supervisor::global().stop(running.id, GRACE);
        }
    }
}

/// Hands the program its `lines` until it takes no more.
fn tell(mut input: ChildStdin, lines: &Receiver<Line>) {
    while let Ok((line, done)) = lines.recv() {
        let written = input.write_all(line.as_bytes()).and_then(|()| input.flush());
        let failed = written.is_err();
        // Whoever waited too long for it is gone.
        let _ = done.try_send(written);
        if failed {
            return;
        }
    }
}

/// How listening to a program came to its end.
#[derive(Debug, PartialEq, Eq)]
enum Heard {
    End,
    /// More waits to be read than any program has reason to say.
    TooMuch,
}

/// What tells a message somebody waits for from one that merely tells something.
#[derive(Deserialize)]
struct Head {
    id: Option<IgnoredAny>,
}

/// Sends on what answers or asks; what a program merely tells is passed over.
fn listen(output: impl Read, send: &SyncSender<Vec<u8>>, waiting: &AtomicUsize) -> Heard {
    let mut output = BufReader::new(output);
    let mut line = Vec::new();
    loop {
        line.clear();
        match (&mut output).take(LONGEST).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return Heard::End,
            Ok(_) => {}
        }
        let head = serde_json::from_slice::<Head>(&line)
            .inspect_err(|error| ide_core::diag::report("reading a line of an MCP program", error));
        if head.is_ok_and(|head| head.id.is_some()) {
            let before = waiting.fetch_add(line.len(), Ordering::AcqRel);
            if before + line.len() > WAITING_BYTES {
                return Heard::TooMuch;
            }
            match send.try_send(std::mem::take(&mut line)) {
                Ok(()) => {}
                Err(TrySendError::Full(_)) => return Heard::TooMuch,
                Err(TrySendError::Disconnected(_)) => return Heard::End,
            }
        }
    }
}

impl Running {
    fn touch(&self) {
        *self.used.lock_repairing(USED, |used| *used = Instant::now()) = Instant::now();
    }

    fn talk(&self) -> std::sync::MutexGuard<'_, Talk> {
        self.talk.lock_repairing("the conversation with an MCP program", |_| {})
    }

    fn ask(&self, method: &str, params: Value) -> Result<Value, Failure> {
        let mut talk = self.talk();
        let era = talk.era()?;
        let answered = talk.ask(&era, method, params);
        self.touch();
        answered
    }
}

impl Peer for Arc<Running> {
    fn ready(&self) -> Result<(), Failure> {
        self.talk().era().map(drop)
    }

    fn tools(&self) -> Result<Vec<Listed>, Failure> {
        all_tools(|params| self.ask("tools/list", params))
    }

    fn call(&self, tool: &Listed, arguments: &Value) -> Result<Outcome, Failure> {
        let params = json!({"name": tool.name, "arguments": arguments});
        answer::outcome(&self.ask("tools/call", params)?)
    }
}

impl Talk {
    /// The program's generation. It is greeted the older way first, as most know no other, and one that knows only
    /// the present way refuses that.
    fn era(&mut self) -> Result<Era, Failure> {
        if let Some(era) = &self.era {
            return Ok(era.clone());
        }
        let first = Era::Handshake {
            version: String::new(),
            session: None,
        };
        let era = match self.ask(&first, "initialize", opening()) {
            Ok(result) => {
                let era = Era::Handshake {
                    version: agreed(&result)?,
                    session: None,
                };
                let deadline = Instant::now() + self.silence;
                self.write(&message(&era, "notifications/initialized", json!({}), None), deadline)?;
                era
            }
            Err(Failure::Refused(_)) => {
                self.ask(&Era::Modern, "server/discover", json!({}))?;
                Era::Modern
            }
            Err(other) => return Err(other),
        };
        self.era = Some(era.clone());
        Ok(era)
    }

    fn write(&self, message: &Value, deadline: Instant) -> Result<(), Failure> {
        let gone = |why: String| Failure::NotSent(format!("the program takes nothing any more: {why}"));
        let (done, heard) = sync_channel(1);
        (self.input.try_send((format!("{message}\n"), done))).map_err(|_| gone("it ended".into()))?;
        match heard.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(written) => written.map_err(|error| gone(error.to_string())),
            Err(RecvTimeoutError::Disconnected) => Err(gone("it ended".into())),
            Err(RecvTimeoutError::Timeout) => {
                self.give_up();
                Err(Failure::Unclear("the program did not take the request in time".into()))
            }
        }
    }

    /// Ends a program that hangs, so that the next request finds a new one.
    fn give_up(&self) {
        self.ended.store(true, Ordering::Release);
        Supervisor::global().stop(self.id, GRACE);
    }

    fn ask(&mut self, era: &Era, method: &str, params: Value) -> Result<Value, Failure> {
        let id = self.next;
        self.next += 1;
        let deadline = Instant::now() + self.silence;
        self.write(&message(era, method, params, Some(id)), deadline)?;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let said = match self.lines.recv_timeout(left) {
                Ok(said) => said,
                Err(RecvTimeoutError::Timeout) => {
                    self.give_up();
                    return Err(Failure::Unclear("the program did not answer in time".into()));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(Failure::Unclear("the program ended before it answered".into()));
                }
            };
            self.waiting.fetch_sub(said.len(), Ordering::AcqRel);
            let said: Value = serde_json::from_slice(&said).map_err(|error| Failure::Malformed(error.to_string()))?;
            if said.get("method").is_some() {
                // The request was sent before, so it is no longer known what became of it.
                (self.write(&refusal(&said), deadline)).map_err(|failure| match failure {
                    Failure::NotSent(why) => Failure::Unclear(why),
                    other => other,
                })?;
            } else if said.get("id") == Some(&json!(id)) {
                return answer::result(said).map_err(super::Sent::failure);
            }
        }
    }
}

/// The answer to what a program asks, which is nothing but whether somebody is there.
fn refusal(asked: &Value) -> Value {
    let id = asked.get("id").cloned().unwrap_or_default();
    if asked.get("method").and_then(Value::as_str) == Some("ping") {
        json!({"jsonrpc": "2.0", "id": id, "result": {}})
    } else {
        json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "not supported"}})
    }
}

#[cfg(test)]
mod tests;
