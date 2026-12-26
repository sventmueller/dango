//! A server's process: launch and `initialize`, crashes and restarts, and the graceful stop.

use ide_core::{IgnoringPoison, LockIgnoringPoison};
use std::io;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use ide_process::tail::Tail;
use ide_process::{Kind, ProcessId};
use lsp_types::Uri;
use serde_json::{Value, json};

use super::STDERR_KEPT;
use crate::capabilities;
use crate::encoding::Encoding;
use crate::error::Error;
use crate::rpc::{Connection, Handler, Responder, told};
use crate::state::{Event, Inner, State, Status, Told};
use crate::uri;

/// A started server process before the state knows it.
struct Process {
    id: ProcessId,
    connection: Arc<Connection>,
    stderr: Arc<Mutex<Tail>>,
}

impl State {
    /// Whether the server is to get a process and `generation` is still the one that starts it.
    fn awaits_process(&self, generation: u64) -> bool {
        self.generation == generation && matches!(self.status, Status::Restarting { .. })
    }

    /// Takes `process` as the one that serves from now on, which knows nothing of the open documents yet.
    fn take_process(&mut self, process: Process) {
        self.process = Some(process.id);
        self.connection = Some(process.connection);
        self.stderr = process.stderr;
        self.capabilities = None;
        self.raw = Value::Null;
        self.encoding = Encoding::Utf16;
        self.registrations.clear();
        for doc in self.documents.values_mut() {
            doc.sync = Told::NeedsOpen;
            doc.tokens = None;
            doc.pulled = None;
        }
    }
}

impl Inner {
    fn set_status(&self, state: &mut State, status: Status) {
        state.status = status;
        self.changed.notify_all();
    }

    /// Starts a process and sends `initialize`, unless the server moved on from `expected`, the generation whose caller
    /// decided to start it, or was stopped; also when that happens while the process starts, which then ends at once.
    pub(super) fn launch(self: &Arc<Self>, expected: u64) -> io::Result<()> {
        let config = &self.config;
        let generation = expected + 1;
        {
            let mut state = self.lock();
            if !state.awaits_process(expected) {
                return Ok(());
            }
            state.generation = generation;
        }
        // Starting a process takes long enough to be felt, and every edit needs the state meanwhile.
        let process = self.start_process(generation)?;
        let (id, connection) = (process.id, process.connection.clone());
        {
            let mut state = self.lock();
            if !state.awaits_process(generation) {
                drop(state);
                self.supervisor.stop(id, config.stop_grace);
                return Ok(());
            }
            self.supervisor.on_stop(
                id,
                graceful(Arc::downgrade(self), connection.clone(), generation, config.stop_grace),
            );
            state.take_process(process);
            self.set_status(&mut state, Status::Starting);
        }
        self.emit(Event::Status(Status::Starting));
        let weak = Arc::downgrade(self);
        let sent = connection.request(
            "initialize",
            self.initialize_params(),
            config.start_timeout,
            Box::new(move |answer| {
                if let Some(inner) = weak.upgrade() {
                    inner.initialized(generation, answer);
                }
            }),
        );
        if sent.is_err() {
            self.gone(generation);
        }
        Ok(())
    }

    fn start_process(self: &Arc<Self>, generation: u64) -> io::Result<Process> {
        let config = &self.config;
        let mut command = Command::new(&config.program);
        command
            .args(&config.args)
            .current_dir(&config.root)
            .env_clear()
            .envs(config.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let spawned = self
            .supervisor
            .spawn(command, Kind::LanguageServer, config.label.clone())?;
        let (Some(stdin), Some(stdout), Some(stderr)) = (spawned.stdin, spawned.stdout, spawned.stderr) else {
            self.supervisor.stop(spawned.id, config.stop_grace);
            return Err(io::Error::other("the server's pipes are missing"));
        };
        let tail = Arc::new(Mutex::new(Tail::new(STDERR_KEPT)));
        let _ = ide_process::tail::collect(stderr, tail.clone());
        let hook = Arc::new(Hook {
            inner: Arc::downgrade(self),
            generation,
        });
        match Connection::start(stdout, stdin, hook, &config.label) {
            Ok(connection) => Ok(Process {
                id: spawned.id,
                connection,
                stderr: tail,
            }),
            Err(error) => {
                self.supervisor.stop(spawned.id, config.stop_grace);
                Err(error)
            }
        }
    }

    /// `launch` for a server that is to start again: a launch that fails counts as a crash of a process that never
    /// ran.
    fn relaunch(self: &Arc<Self>, expected: u64) {
        match self.launch(expected) {
            Ok(()) => return,
            Err(error) => self.failed(&error),
        }
        let generation = expected + 1;
        {
            let mut state = self.lock();
            if !state.awaits_process(generation) {
                return;
            }
            state.status = Status::Starting;
        }
        self.gone(generation);
    }

    fn initialize_params(&self) -> Value {
        let root = uri::from_path(&self.config.root);
        let name = self
            .config
            .root
            .file_name()
            .map_or_else(|| "root".to_string(), |n| n.to_string_lossy().into_owned());
        let mut params = json!({
            "processId": std::process::id(),
            "clientInfo": {"name": ide_product::NAME},
            "rootUri": root,
            "workspaceFolders": [{"uri": root, "name": name}],
            "capabilities": capabilities::client(&self.config.position_encodings, self.config.client_watches_files),
            "trace": "off",
        });
        if let Some(options) = &self.config.initialization_options {
            params["initializationOptions"] = options.clone();
        }
        params
    }

    fn initialized(self: &Arc<Self>, generation: u64, answer: Result<Value, Error>) {
        let result = match answer {
            Ok(result) => result,
            Err(error) => {
                if error != Error::ServerGone {
                    self.failed(&error);
                }
                self.gone(generation);
                return;
            }
        };
        let unreadable;
        {
            let mut state = self.lock();
            if state.generation != generation || state.status != Status::Starting {
                return;
            }
            let mut raw = result.get("capabilities").cloned().unwrap_or(Value::Null);
            if let Some(offered) = raw.as_object_mut() {
                offered.retain(|key, _| !self.config.withheld.contains(&key.as_str()));
            }
            let read = capabilities::read(&raw);
            state.capabilities = read.capabilities.map(Arc::new);
            unreadable = read.unreadable;
            state.encoding = Encoding::from_kind(
                raw.get("positionEncoding")
                    .and_then(Value::as_str)
                    .map(|s| lsp_types::PositionEncodingKind::from(s.to_string()))
                    .as_ref(),
            );
            state.raw = raw;
            let Some(connection) = state.connection.clone() else {
                return;
            };
            told("initialized", connection.notify("initialized", json!({})));
            if !state.settings.is_null() {
                let settings = json!({"settings": state.settings});
                told(
                    "workspace/didChangeConfiguration",
                    connection.notify("workspace/didChangeConfiguration", settings),
                );
            }
            state.running_since = Some(Instant::now());
            self.set_status(&mut state, Status::Running);
            let uris: Vec<Uri> = state.documents.keys().cloned().collect();
            for uri in uris {
                state.flush(&uri);
            }
        }
        if !unreadable.is_empty() {
            self.unreadable_capabilities(&unreadable);
        }
        self.emit(Event::Status(Status::Running));
    }

    /// Says in the server's log why it did not start, which its own standard error does not tell.
    fn failed(&self, error: &dyn std::error::Error) {
        let message = format!("{} did not start: {error}", self.config.label);
        ide_core::diag::report("lsp: start", &message);
        self.emit(Event::Log {
            level: lsp_types::MessageType::ERROR,
            message,
        });
    }

    /// Says which of the server's capabilities `lsp_types` could not read: the editor treats them as not offered.
    fn unreadable_capabilities(&self, unreadable: &[(String, serde_json::Error)]) {
        let detail = unreadable
            .iter()
            .map(|(key, error)| format!("{key}: {error}"))
            .collect::<Vec<_>>()
            .join("; ");
        let message = format!(
            "{}: capabilities not read, treated as not offered: {detail}",
            self.config.label
        );
        ide_core::diag::report("lsp: unreadable server capabilities", &message);
        self.emit(Event::Log {
            level: lsp_types::MessageType::WARNING,
            message,
        });
    }

    /// The process of `generation` ended, or never got going: stopped as asked, or crashed.
    fn gone(self: &Arc<Self>, generation: u64) {
        let (process, stderr, restart) = {
            let mut state = self.lock();
            if state.generation != generation {
                return;
            }
            match state.status {
                Status::Stopping | Status::Stopped => {
                    state.process = None;
                    state.connection = None;
                    let was = state.status;
                    self.set_status(&mut state, Status::Stopped);
                    drop(state);
                    if was == Status::Stopping {
                        self.emit(Event::Status(Status::Stopped));
                    }
                    return;
                }
                Status::Restarting { .. } | Status::Failed => return,
                Status::Starting | Status::Running => {}
            }
            let policy = self.config.restart;
            if state.running_since.is_some_and(|t| t.elapsed() >= policy.stable_after) {
                state.crashes = 0;
            }
            state.crashes += 1;
            state.running_since = None;
            state.connection = None;
            let restart = (state.crashes <= policy.max_restarts).then(|| policy.delay(state.crashes));
            let status = restart.map_or(Status::Failed, |delay| Status::Restarting {
                attempt: state.crashes,
                delay,
            });
            self.set_status(&mut state, status);
            (state.process.take(), state.stderr.clone(), restart)
        };
        let inner = self.clone();
        ide_core::thread::detach_or_run(&format!("lsp-restart-{}", self.config.label), move || {
            inner.recover(generation, process, &stderr, restart);
        });
    }

    /// Reports a crash, waits, and starts the server again unless it was stopped meanwhile.
    fn recover(
        self: &Arc<Self>,
        generation: u64,
        process: Option<ProcessId>,
        stderr: &Mutex<Tail>,
        delay: Option<Duration>,
    ) {
        let grace = self.config.stop_grace;
        let ending = process.and_then(|id| {
            self.supervisor.stop(id, grace);
            self.supervisor.wait(id, grace * 3 + Duration::from_millis(500))
        });
        let stderr = stderr.lock_ignoring_poison().text();
        self.emit(Event::Crashed {
            ending,
            stderr,
            restarting: delay.is_some(),
        });
        let status = self.lock().status;
        self.emit(Event::Status(status));
        let Some(delay) = delay else {
            return;
        };
        let deadline = Instant::now() + delay;
        let mut state = self.lock();
        loop {
            if state.generation != generation || !matches!(state.status, Status::Restarting { .. }) {
                return;
            }
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            state = self.changed.wait_timeout(state, deadline - now).ignoring_poison().0;
        }
        drop(state);
        self.relaunch(generation);
    }

    pub(super) fn stop(self: &Arc<Self>) {
        let process = {
            let mut state = self.lock();
            match state.status {
                Status::Stopped | Status::Stopping => return,
                Status::Failed | Status::Restarting { .. } if state.process.is_none() => {
                    self.set_status(&mut state, Status::Stopped);
                    drop(state);
                    self.emit(Event::Status(Status::Stopped));
                    return;
                }
                _ => {}
            }
            self.set_status(&mut state, Status::Stopping);
            state.process
        };
        self.emit(Event::Status(Status::Stopping));
        match process {
            Some(id) => self.supervisor.stop(id, self.config.stop_grace),
            None => {
                let mut state = self.lock();
                self.set_status(&mut state, Status::Stopped);
                drop(state);
                self.emit(Event::Status(Status::Stopped));
            }
        }
    }

    pub(super) fn restart(self: &Arc<Self>) {
        let (process, generation) = {
            let mut state = self.lock();
            // What waits or starts for an earlier crash or restart finds itself overtaken.
            state.generation += 1;
            state.crashes = 0;
            state.running_since = None;
            state.connection = None;
            self.set_status(
                &mut state,
                Status::Restarting {
                    attempt: 0,
                    delay: Duration::ZERO,
                },
            );
            (state.process.take(), state.generation)
        };
        self.emit(Event::Status(Status::Restarting {
            attempt: 0,
            delay: Duration::ZERO,
        }));
        let inner = self.clone();
        ide_core::thread::detach_or_run(&format!("lsp-restart-{}", self.config.label), move || {
            if let Some(id) = process {
                inner.supervisor.stop(id, inner.config.stop_grace);
                inner
                    .supervisor
                    .wait(id, inner.config.stop_grace * 3 + Duration::from_millis(500));
            }
            inner.relaunch(generation);
        });
    }
}

/// The supervisor's first step when the process is stopped: `shutdown`, wait for its answer, `exit`.
fn graceful(inner: Weak<Inner>, connection: Arc<Connection>, generation: u64, grace: Duration) -> impl FnOnce() + Send {
    move || {
        if let Some(inner) = inner.upgrade() {
            let mut state = inner.lock();
            if state.generation == generation && matches!(state.status, Status::Starting | Status::Running) {
                inner.set_status(&mut state, Status::Stopping);
                drop(state);
                inner.emit(Event::Status(Status::Stopping));
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let asked = connection.request(
            "shutdown",
            Value::Null,
            grace,
            Box::new(move |answer| {
                let _ = tx.send(answer);
            }),
        );
        if asked.is_ok() {
            let _ = rx.recv_timeout(grace);
        }
        let _ = connection.notify("exit", Value::Null);
        connection.end_input();
    }
}

/// Hears one process's connection; knows its generation so that news from an older process is dropped.
struct Hook {
    inner: Weak<Inner>,
    generation: u64,
}

impl Handler for Hook {
    fn notification(&self, method: &str, params: Value) {
        if let Some(inner) = self.inner.upgrade() {
            crate::incoming::notification(&inner, method, params);
        }
    }

    fn request(&self, method: &str, params: Value, responder: Responder) {
        match self.inner.upgrade() {
            Some(inner) => crate::incoming::request(&inner, method, params, responder),
            None => responder.fail(-32800, "the client closed the server"),
        }
    }

    fn closed(&self) {
        if let Some(inner) = self.inner.upgrade() {
            inner.gone(self.generation);
        }
    }
}
