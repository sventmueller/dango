//! What the session tests of every path share, behind the feature `testing`: a stand-in agent written as a shell
//! script, the environment it runs in, the events a session tells, and waiting for what a session does on its own
//! threads.
#![expect(clippy::panic, reason = "test support: a failure is the test's report")]

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ide_core::LockIgnoringPoison;
use ide_thread::UserMessage;

/// How long a test waits for what a session does on its own threads before it fails.
pub const WAIT: Duration = Duration::from_secs(15);

/// The `PATH` a stand-in runs with: the system's tools alone, so no agent the machine has installed takes its place.
pub const PATH: &str = "/usr/bin:/bin";

/// The environment of a stand-in: [`PATH`] and `vars`.
pub fn env(vars: &[(&str, &str)]) -> Vec<(String, String)> {
    std::iter::once(("PATH", PATH))
        .chain(vars.iter().copied())
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

/// Writes `body` as the executable script `name` in `dir`; its path.
pub fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, body).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    path
}

/// A stand-in `name` in `dir` that only waits, for a session whose agent never says anything.
pub fn sleeper(dir: &Path, name: &str) -> PathBuf {
    script(dir, name, "#!/bin/sh\nexec sleep 30\n")
}

/// A prompt of `text` alone.
pub fn message(text: &str) -> UserMessage {
    UserMessage {
        text: text.into(),
        ..UserMessage::default()
    }
}

/// Waits up to [`WAIT`] until `check` holds; fails the test naming `what` otherwise.
pub fn wait(what: &str, check: impl Fn() -> bool) {
    ide_core::testing::eventually(WAIT, what, check);
}

/// Waits up to [`WAIT`] for an event on `events` that `want` accepts, dropping the ones before it.
pub fn wait_for<E>(events: &Receiver<E>, mut want: impl FnMut(&E) -> bool) -> E {
    let deadline = Instant::now() + WAIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let event = events
            .recv_timeout(left)
            .unwrap_or_else(|e| panic!("the awaited event did not come in time: {e}"));
        if want(&event) {
            return event;
        }
    }
}

/// Whether `events` tells the session's end within [`WAIT`].
pub fn hears_end<E>(events: &Receiver<crate::Event<E>>) -> bool {
    let deadline = Instant::now() + WAIT;
    std::iter::from_fn(|| {
        events
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .ok()
    })
    .any(|event| matches!(event, crate::Event::Ended { .. }))
}

/// The events a session told, kept for the test to look at.
#[derive(Debug)]
pub struct Events<E>(Mutex<Vec<E>>);

impl<E> Default for Events<E> {
    fn default() -> Events<E> {
        Events(Mutex::new(Vec::new()))
    }
}

impl<E: Send + 'static> Events<E> {
    /// A new, empty list.
    pub fn new() -> Arc<Events<E>> {
        Arc::new(Events::default())
    }

    /// What a session tells its events to, which keeps them here.
    pub fn sink(self: &Arc<Self>) -> impl Fn(E) + Send + Sync + 'static {
        let events = Arc::clone(self);
        move |event| events.0.lock_ignoring_poison().push(event)
    }

    /// Whether an event `wanted` accepts was told.
    pub fn has(&self, wanted: impl Fn(&E) -> bool) -> bool {
        self.0.lock_ignoring_poison().iter().any(wanted)
    }

    /// The events told so far.
    pub fn lock(&self) -> MutexGuard<'_, Vec<E>> {
        self.0.lock_ignoring_poison()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    #[test]
    fn a_stand_in_runs_with_the_system_path_and_events_are_kept_and_awaited() {
        let dir = ide_core::testing::scratch("agent-testing");
        let script = script(&dir, "agent", "#!/bin/sh\necho \"$PATH $GREETING\"\n");
        let output = std::process::Command::new(&script)
            .env_clear()
            .envs(env(&[("GREETING", "hello")]))
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout), "/usr/bin:/bin hello\n");
        assert_eq!(message("hi").text, "hi");
        let events = Events::new();
        let sink = events.sink();
        sink(1);
        sink(2);
        assert!(events.has(|e| *e == 2) && !events.has(|e| *e == 3));
        assert_eq!(*events.lock(), [1, 2]);
        wait("a check that holds", || true);
        let (tx, rx) = channel();
        tx.send(1).unwrap();
        tx.send(2).unwrap();
        assert_eq!(wait_for(&rx, |e| *e == 2), 2);
        let (tx, rx) = channel::<crate::Event<String>>();
        tx.send(crate::Event::Capabilities).unwrap();
        tx.send(crate::Event::Ended { stderr: String::new() }).unwrap();
        assert!(hears_end(&rx));
    }
}
