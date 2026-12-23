//! The life of an agent's process that every session shares: starting it under the supervisor, the thread behind
//! the state lock, telling the events, the end of its error output, and ending once, also after a panic.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{ChildStderr, ChildStdin, ChildStdout, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use ide_core::{LockIgnoringPoison, LockRepairing};
use ide_process::tail::{self, Tail};
use ide_process::{Kind, ProcessId, Supervisor};
use ide_thread::{Change, Thread, Update};

use crate::event::Event;
use crate::session_error::{Cause, SessionError};

const STDERR_LIMIT: usize = 64 * 1024;

/// How long the end of a session waits for the stderr of an agent that exited on its own.
const LAST_WORDS: Duration = Duration::from_millis(500);

/// How long a process that is stopped because its session ended gets before the supervisor's signals.
pub const END_GRACE: Duration = Duration::from_millis(500);

/// How many lines of the agent's error output the notice of its unasked end shows.
const LAST_LINES: usize = 20;

/// Why the agent's process did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartError {
    NotFound(PathBuf),
    Start(Cause),
}

/// The agent's process with its pipes.
pub struct Started {
    /// The supervisor's number for it.
    pub id: ProcessId,
    pub stdin: ChildStdin,
    pub stdout: ChildStdout,
    pub stderr: ChildStderr,
}

/// Starts `command`, which runs `program`, as an agent under `supervisor`, named `label`.
pub fn spawn(
    supervisor: &Supervisor,
    program: &Path,
    command: Command,
    label: impl Into<String>,
) -> Result<Started, StartError> {
    if !program.is_file() {
        return Err(StartError::NotFound(program.to_path_buf()));
    }
    let spawned = supervisor
        .spawn(command, Kind::Agent, label)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => StartError::NotFound(program.to_path_buf()),
            _ => StartError::Start(Cause::new(e)),
        })?;
    let (Some(stdin), Some(stdout), Some(stderr)) = (spawned.stdin, spawned.stdout, spawned.stderr) else {
        supervisor.stop(spawned.id, END_GRACE);
        return Err(StartError::Start(Cause::said("the pipes are missing")));
    };
    Ok(Started {
        id: spawned.id,
        stdin,
        stdout,
        stderr,
    })
}

/// The state of a session behind its lock, which holds the thread it fills.
pub trait SessionState: Send {
    fn thread(&self) -> &Arc<Thread>;
    fn thread_mut(&mut self) -> &mut Arc<Thread>;
    /// Restores what a panic halfway through a change under the state lock may have left inconsistent.
    fn repair(&mut self) {
        Arc::make_mut(self.thread_mut()).repair();
    }
}

/// Implements [`SessionState`] for a path's state `$state`, whose thread is its field `thread`.
#[macro_export]
macro_rules! session_state {
    ($state:ty) => {
        impl $crate::SessionState for $state {
            fn thread(&self) -> &::std::sync::Arc<::ide_thread::Thread> {
                &self.thread
            }
            fn thread_mut(&mut self) -> &mut ::std::sync::Arc<::ide_thread::Thread> {
                &mut self.thread
            }
        }
    };
}

/// How a session ends, for what its path adds to the thread then.
pub struct Ending {
    /// Whether the end was asked for, by `stop` or the supervisor.
    pub asked: bool,
    /// The end of the agent's error output.
    pub stderr: String,
}

impl Ending {
    /// The last lines of the agent's error output, which the notice of an end nobody asked for shows.
    pub fn last_words(&self) -> String {
        let last: Vec<&str> = self.stderr.trim().lines().rev().take(LAST_LINES).collect();
        last.into_iter().rev().collect::<Vec<_>>().join("\n")
    }
}

type Sink<E> = Box<dyn Fn(Event<E>) + Send + Sync>;

/// The part of a session every path has: the process, the state with its thread, the events and the end. `S` is the
/// path's state, `E` its error.
pub struct Core<S, E> {
    label: &'static str,
    supervisor: Supervisor,
    process: ProcessId,
    state: Mutex<S>,
    sink: Sink<E>,
    stderr: Arc<Mutex<Tail>>,
    stderr_reader: Mutex<Option<tail::Collecting>>,
    ended: AtomicBool,
    stopping: AtomicBool,
}

impl<S: SessionState, E> Core<S, E> {
    /// The core of a session whose process `id` writes its errors to `stderr`, which is read from now on; `label`
    /// names the path in reports.
    pub fn new(
        label: &'static str,
        supervisor: &Supervisor,
        id: ProcessId,
        stderr: impl Read + Send + 'static,
        state: S,
        sink: impl Fn(Event<E>) + Send + Sync + 'static,
    ) -> Core<S, E> {
        let tail = Arc::new(Mutex::new(Tail::new(STDERR_LIMIT)));
        Core {
            label,
            supervisor: supervisor.clone(),
            process: id,
            state: Mutex::new(state),
            sink: Box::new(sink),
            stderr_reader: Mutex::new(tail::collect(stderr, tail.clone()).ok()),
            stderr: tail,
            ended: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
        }
    }

    pub fn supervisor(&self) -> &Supervisor {
        &self.supervisor
    }

    /// The supervisor's number for the process.
    pub fn process(&self) -> ProcessId {
        self.process
    }

    pub fn state(&self) -> MutexGuard<'_, S> {
        self.state.lock_repairing(self.label, S::repair)
    }

    /// Tells `event`; a panic of the one who hears it costs that event, not the session, and is reported.
    pub fn emit(&self, event: Event<E>) {
        let told = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.sink)(event)));
        if let Err(payload) = told {
            let what = format!("{}: telling an event", self.label);
            ide_core::diag::report(&what, ide_core::panic::message(&*payload));
        }
    }

    pub fn fail(&self, error: E) {
        self.emit(Event::Failed(error));
    }

    /// Tells the failure of a request nobody waits for, such as stopping the turn, unless the session ends meanwhile.
    pub fn fail_unless_ending(&self, error: E) {
        if !self.is_ended() && !self.is_stopping() {
            self.fail(error);
        }
    }

    /// Tells `changes`, unless there are none.
    pub fn emit_changes(&self, changes: Vec<Change>) {
        if !changes.is_empty() {
            self.emit(Event::Changed(changes));
        }
    }

    /// Changes the state as `change` does and applies the updates it returns to the thread under the same lock, so
    /// nobody sees the one without the other; what changed is told once the lock is free. `change` must neither take
    /// the state again nor tell an event.
    pub fn change<R>(&self, change: impl FnOnce(&mut S) -> (Vec<Update>, R)) -> R {
        let (changes, result) = {
            let mut state = self.state();
            let (updates, result) = change(&mut state);
            (applied(&mut *state, updates), result)
        };
        self.emit_changes(changes);
        result
    }

    /// [`Core::change`] for a change that gives nothing back.
    pub fn update(&self, change: impl FnOnce(&mut S) -> Vec<Update>) {
        self.change(|state| (change(state), ()));
    }

    /// [`Core::change`] for a change that may be refused; a refused one must have left the state as it was.
    pub fn try_change<R, F>(&self, change: impl FnOnce(&mut S) -> Result<(Vec<Update>, R), F>) -> Result<R, F> {
        self.change(|state| match change(state) {
            Ok((updates, result)) => (updates, Ok(result)),
            Err(refused) => (Vec::new(), Err(refused)),
        })
    }

    /// Applies `updates`, which nothing else of the state goes with, to the thread and tells what changed.
    pub fn apply(&self, updates: Vec<Update>) {
        self.update(|_| updates);
    }

    /// The thread as it is now, shared with the session, which copies it before its next change.
    pub fn snapshot(&self) -> Arc<Thread> {
        Arc::clone(self.state().thread())
    }

    /// Reads the thread without copying it.
    pub fn with_thread<R>(&self, read: impl FnOnce(&Thread) -> R) -> R {
        read(self.state().thread())
    }

    pub fn is_ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }

    /// Whether the end was asked for.
    pub fn is_stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }

    /// Notes that the end is asked for, so that it is not told as a failure.
    pub fn set_stopping(&self) {
        self.stopping.store(true, Ordering::SeqCst);
    }

    /// Asks for the end: the process gets `grace` before the supervisor's signals.
    pub fn stop(&self, grace: Duration) {
        self.set_stopping();
        self.supervisor.stop(self.process, grace);
    }

    /// The end of the agent's error output so far.
    pub fn stderr(&self) -> String {
        self.stderr.lock_ignoring_poison().text()
    }

    /// Gives the stderr reader a moment to take in what the agent wrote just before it exited; a grandchild that
    /// keeps stderr open must not hold the session's end.
    pub fn await_stderr(&self) {
        if let Some(reader) = self.stderr_reader.lock_ignoring_poison().take() {
            reader.wait(LAST_WORDS);
        }
    }

    /// Marks the session ended; false when it was already, so that only the first end goes on.
    pub fn begin_end(&self) -> bool {
        !self.ended.swap(true, Ordering::SeqCst)
    }

    /// Ends the session once, as [`Core::tell_end`] does; a second call does nothing.
    pub fn end(&self, settle: impl FnOnce(&mut S, &Ending) -> Vec<Update>) {
        if self.begin_end() {
            self.tell_end(settle);
        }
    }

    /// Tells the end that [`Core::begin_end`] began: waits for the agent's last words unless the end was asked for,
    /// applies what `settle` makes of the end, closes what the thread still shows as going on, stops the process and
    /// tells the end.
    pub fn tell_end(&self, settle: impl FnOnce(&mut S, &Ending) -> Vec<Update>) {
        let asked = self.is_stopping();
        if !asked {
            self.await_stderr();
        }
        let ending = Ending {
            asked,
            stderr: self.stderr(),
        };
        let changes = {
            let mut state = self.state();
            let updates = settle(&mut state, &ending);
            let mut changes = applied(&mut *state, updates);
            changes.extend(finished(&mut *state));
            changes
        };
        self.emit_changes(changes);
        self.supervisor.stop(self.process, END_GRACE);
        self.emit(Event::Ended { stderr: ending.stderr });
    }

    /// The failure of a session whose threads did not start because of `error`; its process is stopped.
    pub fn not_started<X>(&self, error: std::io::Error) -> SessionError<X> {
        self.stop(END_GRACE);
        SessionError::NotStarted(Cause::new(error))
    }

    /// Ends the session after a panic on one of its threads as `finish` does; when the panic came from `finish`
    /// itself, before it told the end, the turn and what it left open are closed, the process is stopped and the
    /// end told here.
    pub fn end_after_panic(&self, finish: impl FnOnce()) {
        let told = !self.is_ended() && ide_core::lane::contained(finish).is_some();
        if !told {
            let changes = ide_core::lane::contained(|| finished(&mut *self.state()));
            self.emit_changes(changes.unwrap_or_default());
            self.supervisor.stop(self.process, END_GRACE);
            self.emit(Event::Ended { stderr: self.stderr() });
        }
    }
}

fn applied<S: SessionState>(state: &mut S, updates: Vec<Update>) -> Vec<Change> {
    if updates.is_empty() {
        return Vec::new();
    }
    Arc::make_mut(state.thread_mut()).apply_all(updates)
}

/// Ends what the thread of a session that is over still shows as streaming, running or waiting.
fn finished<S: SessionState>(state: &mut S) -> Vec<Change> {
    let updates = state.thread().unfinished(SystemTime::now());
    applied(state, updates)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use ide_thread::{EntryKind, Status, ThreadId, ToolCall, ToolKind, ToolStatus};

    use super::*;

    struct State {
        thread: Arc<Thread>,
        note: u8,
        /// The folder of the stand-in agent, which goes with the session.
        _folder: ide_core::testing::Scratch,
    }

    crate::session_state!(State);

    fn started(sink: impl Fn(Event<String>) + Send + Sync + 'static) -> (Core<State, String>, Supervisor) {
        let dir = ide_core::testing::scratch("agent-core");
        let script = crate::testing::script(&dir, "agent", "#!/bin/sh\necho last words >&2\nexec sleep 30\n");
        let supervisor = Supervisor::new();
        let mut command = Command::new(&script);
        command
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let started = spawn(&supervisor, &script, command, "agent").unwrap();
        let thread = Thread::new(ThreadId::from("t"), "agent", dir.to_path_buf());
        let state = State {
            thread: Arc::new(thread),
            note: 0,
            _folder: dir,
        };
        let core = Core::new("test", &supervisor, started.id, started.stderr, state, sink);
        (core, supervisor)
    }

    /// Lets the thread run the tool call `c1`.
    fn running(core: &Core<State, String>) {
        let mut call = ToolCall::new("c1", "Bash", ToolKind::Execute);
        call.status = ToolStatus::InProgress;
        let put = crate::mapping::put("c1".into(), SystemTime::now(), EntryKind::ToolCall(call));
        core.apply(vec![put, Update::Status(Status::Running)]);
    }

    fn call_failed(core: &Core<State, String>) -> bool {
        core.with_thread(|thread| {
            let kind = thread.entry_by_key("c1").map(|entry| &entry.kind);
            matches!(kind, Some(EntryKind::ToolCall(call)) if call.status == ToolStatus::Failed)
        })
    }

    #[test]
    fn a_change_and_its_updates_are_seen_together_and_told_with_the_lock_free() {
        type Shared = Arc<Core<State, String>>;
        let of: Arc<std::sync::OnceLock<std::sync::Weak<Core<State, String>>>> = Arc::default();
        let (theirs, (tx, rx)) = (of.clone(), channel());
        let (core, _supervisor) = started(move |event| {
            let shared: Option<Shared> = theirs.get().and_then(std::sync::Weak::upgrade);
            if let (Some(core), Event::Changed(_)) = (shared, event) {
                let free = core.state.try_lock().map(|state| (state.note, state.thread.status()));
                let _ = tx.send(free.ok());
            }
        });
        let core = Arc::new(core);
        assert!(of.set(Arc::downgrade(&core)).is_ok());
        let result = core.change(|state| {
            state.note = 7;
            (vec![Update::Status(Status::Running)], "done")
        });
        assert_eq!(result, "done");
        assert_eq!(rx.try_recv().unwrap(), Some((7, Status::Running)));
        core.update(|state| {
            state.note = 8;
            Vec::new()
        });
        assert!(rx.try_recv().is_err(), "a change the thread does not show is not told");
        assert_eq!(core.state().note, 8);
        core.stop(Duration::ZERO);
    }

    #[test]
    fn the_end_closes_the_turn_and_the_open_tool_calls_its_path_left() {
        let (core, _supervisor) = started(drop);
        running(&core);
        core.end(|_, _| Vec::new());
        assert!(call_failed(&core));
        assert_eq!(core.with_thread(Thread::status), Status::Idle);
    }

    #[test]
    fn a_panic_while_ending_closes_the_turn_and_the_open_tool_calls_too() {
        let (core, _supervisor) = started(drop);
        running(&core);
        core.end_after_panic(|| core.end(|_, _| panic!("in the end")));
        assert!(call_failed(&core));
        assert_eq!(core.with_thread(Thread::status), Status::Idle);
    }

    #[test]
    fn a_missing_program_is_not_found_before_anything_starts() {
        let missing = Path::new("/nonexistent/agent");
        let started = spawn(&Supervisor::new(), missing, Command::new(missing), "agent");
        assert!(matches!(started, Err(StartError::NotFound(path)) if path == missing));
    }

    #[test]
    fn the_end_is_told_once_with_the_agents_last_words_and_stops_the_process() {
        let (tx, rx) = channel();
        let (core, supervisor) = started(move |event| drop(tx.send(event)));
        core.apply(vec![Update::Status(Status::Running)]);
        assert!(matches!(rx.recv().unwrap(), Event::Changed(_)));
        ide_core::testing::eventually(Duration::from_secs(10), "the agent's last words", || {
            core.stderr().contains("last words")
        });
        core.end(|state, ending| {
            assert!(!ending.asked);
            assert_eq!(ending.last_words(), "last words");
            assert_eq!(state.thread.status(), Status::Running);
            vec![Update::Status(Status::Idle)]
        });
        core.end(|_, _| panic!("a second end does nothing"));
        assert!(matches!(rx.recv().unwrap(), Event::Changed(_)));
        assert!(matches!(rx.recv().unwrap(), Event::Ended { stderr } if stderr.contains("last words")));
        assert!(core.is_ended());
        assert!(supervisor.wait(core.process(), Duration::from_secs(10)).is_some());
    }

    #[test]
    fn a_panic_of_the_one_who_hears_costs_the_event_not_the_session() {
        let (tx, rx) = channel();
        let (core, _supervisor) = started(move |event| {
            if matches!(event, Event::Capabilities) {
                panic!("in the sink");
            }
            drop(tx.send(event));
        });
        core.emit(Event::Capabilities);
        core.fail("refused".to_string());
        assert_eq!(rx.recv().unwrap(), Event::Failed("refused".to_string()));
        core.stop(Duration::ZERO);
    }

    #[test]
    fn a_failure_nobody_waits_for_is_told_only_while_the_session_runs() {
        let (tx, rx) = channel();
        let (core, supervisor) = started(move |event| drop(tx.send(event)));
        core.fail_unless_ending("refused".to_string());
        assert_eq!(rx.recv().unwrap(), Event::Failed("refused".to_string()));
        let failed: SessionError<()> = core.not_started(std::io::Error::other("no thread"));
        assert_eq!(failed, SessionError::NotStarted("no thread".into()));
        core.fail_unless_ending("late".to_string());
        assert!(rx.try_recv().is_err(), "the session ends");
        assert!(supervisor.wait(core.process(), Duration::from_secs(10)).is_some());
    }

    #[test]
    fn a_panic_under_the_state_lock_leaves_the_state_repaired_for_the_next() {
        let (core, _supervisor) = started(drop);
        core.apply(vec![Update::Status(Status::Running)]);
        std::thread::scope(|scope| {
            let halfway = scope.spawn(|| {
                let _state = core.state();
                panic!("halfway through a change");
            });
            assert!(halfway.join().is_err());
        });
        assert!(core.state.is_poisoned());
        core.apply(vec![Update::Status(Status::Idle)]);
        assert!(!core.state.is_poisoned());
        assert_eq!(core.with_thread(Thread::status), Status::Idle);
        core.stop(Duration::ZERO);
    }

    #[test]
    fn a_panic_while_ending_is_told_as_the_end_and_stops_the_process() {
        let (tx, rx) = channel();
        let (core, supervisor) = started(move |event| drop(tx.send(event)));
        core.end_after_panic(|| panic!("in the end"));
        assert!(matches!(rx.recv().unwrap(), Event::Ended { .. }));
        assert!(supervisor.wait(core.process(), Duration::from_secs(10)).is_some());
        let (tx, rx) = channel();
        let (core, _supervisor) = started(move |event| drop(tx.send(event)));
        core.end_after_panic(|| core.end(|_, _| Vec::new()));
        assert!(matches!(rx.recv().unwrap(), Event::Ended { .. }));
        assert!(rx.try_recv().is_err(), "the end is told once");
    }
}
