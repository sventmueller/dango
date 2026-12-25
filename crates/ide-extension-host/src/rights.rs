//! What each extension may do on this Mac (E551): the user is asked at the first use, and the call that needs the
//! right waits for the answer.

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use ide_core::{Cancel, IgnoringPoison, LockIgnoringPoison, atomic_write};
use ide_extensions::ExtensionId;
use serde::{Deserialize, Serialize};

/// How often a waiting call looks whether it was cancelled.
const LOOK: Duration = Duration::from_millis(250);

/// Something an extension may do once the user allowed it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Right {
    /// Load from this host, in lower case and with its port when that is not the usual one.
    Host(String),
    /// Install this npm package, whatever its version.
    Npm(String),
    /// Start this program, by its name when that is how it is found on the PATH, else by its path.
    Program(String),
    /// Start the programs in the extension's own folder, those it loaded.
    OwnPrograms,
}

impl fmt::Display for Right {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Right::Host(host) => write!(f, "loading from {host}"),
            Right::Npm(package) => write!(f, "installing the npm package {package}"),
            Right::Program(program) => write!(f, "starting {program}"),
            Right::OwnPrograms => f.write_str("starting the programs it loaded"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Allowed,
    Refused,
}

/// All that calls of one extension wait for. Each change brings the whole list again, so one dialog can grow and
/// shrink with it; an empty list means that nothing waits any more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub extension: ExtensionId,
    pub rights: Vec<Right>,
}

/// Why a call may not go on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Denied {
    Refused(Right),
    /// The dialog was closed without an answer.
    Unanswered(Right),
    Cancelled,
}

impl fmt::Display for Denied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Denied::Refused(right) => write!(f, "the user did not allow {right}"),
            Denied::Unanswered(right) => write!(f, "the user did not answer whether {right} is allowed"),
            Denied::Cancelled => f.write_str("the extension was stopped"),
        }
    }
}

type Asking = Box<dyn Fn(Request) + Send + Sync>;

pub(crate) struct Rights {
    file: PathBuf,
    ask: Asking,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    decided: BTreeMap<ExtensionId, BTreeMap<Right, Decision>>,
    /// The rights calls wait for, in the order they came up, and how many wait for each.
    waiting: BTreeMap<ExtensionId, Vec<(Right, usize)>>,
}

/// The rights as their file holds them.
#[derive(Default, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    extensions: BTreeMap<ExtensionId, Vec<Entry>>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    right: Right,
    decision: Decision,
}

impl Rights {
    /// The rights kept in `file`; `ask` hears what is to be asked of the user.
    pub(crate) fn open(file: PathBuf, ask: Asking) -> io::Result<Rights> {
        let kept: Kept = atomic_write::read_json(&file)?.unwrap_or_default();
        let decided = kept
            .extensions
            .into_iter()
            .map(|(id, entries)| (id, entries.into_iter().map(|one| (one.right, one.decision)).collect()))
            .collect();
        Ok(Rights {
            file,
            ask,
            state: Mutex::new(State {
                decided,
                waiting: BTreeMap::new(),
            }),
            changed: Condvar::new(),
        })
    }

    pub(crate) fn of(&self, extension: &ExtensionId) -> Vec<(Right, Decision)> {
        let state = self.state.lock_ignoring_poison();
        let decided = state.decided.get(extension);
        decided
            .into_iter()
            .flatten()
            .map(|(right, decision)| (right.clone(), *decision))
            .collect()
    }

    pub(crate) fn decision(&self, extension: &ExtensionId, right: &Right) -> Option<Decision> {
        self.state.lock_ignoring_poison().decision(extension, right)
    }

    /// Returns once `extension` has `right`, asking the user if they have not decided yet and waiting for the answer.
    pub(crate) fn need(&self, extension: &ExtensionId, right: Right, cancel: &Cancel) -> Result<(), Denied> {
        let mut state = self.state.lock_ignoring_poison();
        if let Some(decision) = state.decision(extension, &right) {
            return verdict(decision, right);
        }
        if state.wait_for(extension, &right) {
            state = self.tell(state, extension);
        }
        loop {
            if let Some(decision) = state.decision(extension, &right) {
                return verdict(decision, right);
            }
            if !state.is_waited_for(extension, &right) {
                return Err(Denied::Unanswered(right));
            }
            if cancel.is_cancelled() {
                if state.give_up(extension, &right) {
                    drop(self.tell(state, extension));
                }
                return Err(Denied::Cancelled);
            }
            state = self.changed.wait_timeout(state, LOOK).ignoring_poison().0;
        }
    }

    /// Keeps the user's answers and lets the calls go on that waited for them.
    pub(crate) fn decide(&self, extension: &ExtensionId, answers: &[(Right, Decision)]) -> io::Result<()> {
        let mut state = self.state.lock_ignoring_poison();
        let decided = state.decided.entry(extension.clone()).or_default();
        decided.extend(answers.iter().cloned());
        let waited = state.settle(extension, |right| answers.iter().any(|(answered, _)| answered == right));
        let kept = self.keep(&state);
        self.changed.notify_all();
        if waited {
            drop(self.tell(state, extension));
        }
        kept
    }

    /// The user closed the dialog: what waits fails, and the next use asks again.
    pub(crate) fn dismiss(&self, extension: &ExtensionId) {
        let mut state = self.state.lock_ignoring_poison();
        let waited = state.settle(extension, |_| true);
        self.changed.notify_all();
        if waited {
            drop(self.tell(state, extension));
        }
    }

    /// Forgets the decision on `right`, or on all without one, so that the next use asks again.
    pub(crate) fn forget(&self, extension: &ExtensionId, right: Option<&Right>) -> io::Result<()> {
        let mut state = self.state.lock_ignoring_poison();
        match right {
            Some(right) => {
                if let Some(decided) = state.decided.get_mut(extension) {
                    decided.remove(right);
                }
            }
            None => {
                state.decided.remove(extension);
            }
        }
        self.keep(&state)
    }

    fn keep(&self, state: &State) -> io::Result<()> {
        let entries = |decided: &BTreeMap<Right, Decision>| {
            decided
                .iter()
                .map(|(right, decision)| Entry {
                    right: right.clone(),
                    decision: *decision,
                })
                .collect::<Vec<_>>()
        };
        let extensions = state
            .decided
            .iter()
            .filter(|(_, decided)| !decided.is_empty())
            .map(|(id, decided)| (id.clone(), entries(decided)))
            .collect();
        if let Some(folder) = self.file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        atomic_write::write_json(&self.file, &Kept { extensions })
    }

    /// Tells what waits now, without holding the lock while the listener runs.
    fn tell<'a>(&'a self, state: MutexGuard<'a, State>, extension: &ExtensionId) -> MutexGuard<'a, State> {
        let waiting = state.waiting.get(extension);
        let rights = waiting.into_iter().flatten().map(|(right, _)| right.clone()).collect();
        drop(state);
        (self.ask)(Request {
            extension: extension.clone(),
            rights,
        });
        self.state.lock_ignoring_poison()
    }
}

fn verdict(decision: Decision, right: Right) -> Result<(), Denied> {
    match decision {
        Decision::Allowed => Ok(()),
        Decision::Refused => Err(Denied::Refused(right)),
    }
}

impl State {
    fn decision(&self, extension: &ExtensionId, right: &Right) -> Option<Decision> {
        self.decided.get(extension)?.get(right).copied()
    }

    fn is_waited_for(&self, extension: &ExtensionId, right: &Right) -> bool {
        let waiting = self.waiting.get(extension);
        waiting.is_some_and(|all| all.iter().any(|(waited, _)| waited == right))
    }

    /// One more call waits for `right`; whether it is the first.
    fn wait_for(&mut self, extension: &ExtensionId, right: &Right) -> bool {
        let waiting = self.waiting.entry(extension.clone()).or_default();
        if let Some((_, calls)) = waiting.iter_mut().find(|(waited, _)| waited == right) {
            *calls += 1;
            return false;
        }
        waiting.push((right.clone(), 1));
        true
    }

    /// One call fewer waits for `right`; whether it was the last.
    fn give_up(&mut self, extension: &ExtensionId, right: &Right) -> bool {
        let Some(waiting) = self.waiting.get_mut(extension) else {
            return false;
        };
        if let Some((_, calls)) = waiting.iter_mut().find(|(waited, _)| waited == right) {
            *calls -= 1;
        }
        let before = waiting.len();
        waiting.retain(|(_, calls)| *calls > 0);
        waiting.len() != before
    }

    /// Takes the rights off the list that are `settled`; whether there was one.
    fn settle(&mut self, extension: &ExtensionId, settled: impl Fn(&Right) -> bool) -> bool {
        let Some(waiting) = self.waiting.get_mut(extension) else {
            return false;
        };
        let before = waiting.len();
        waiting.retain(|(right, _)| !settled(right));
        waiting.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, channel};

    fn rights(file: PathBuf) -> (Arc<Rights>, Receiver<Vec<Right>>) {
        let (asked, requests) = channel();
        let asked = Mutex::new(asked);
        let ask = move |request: Request| asked.lock().unwrap().send(request.rights).unwrap();
        (Arc::new(Rights::open(file, Box::new(ask)).unwrap()), requests)
    }

    fn host(name: &str) -> Right {
        Right::Host(name.into())
    }

    fn need(
        rights: &Arc<Rights>,
        id: &ExtensionId,
        right: Right,
        cancel: &Cancel,
    ) -> std::thread::JoinHandle<Result<(), Denied>> {
        let (rights, id, cancel) = (rights.clone(), id.clone(), cancel.clone());
        std::thread::spawn(move || rights.need(&id, right, &cancel))
    }

    #[test]
    fn calls_wait_in_one_request_that_grows_and_go_on_with_the_answer() {
        let dir = ide_core::testing::scratch("rights");
        let file = dir.join("deep/rights.json");
        let (rights, requests) = rights(file.clone());
        let (id, cancel) = (ExtensionId::new("birch").unwrap(), Cancel::new());
        let first = need(&rights, &id, host("a.example"), &cancel);
        assert_eq!(requests.recv().unwrap(), [host("a.example")]);
        let second = need(&rights, &id, Right::OwnPrograms, &cancel);
        assert_eq!(requests.recv().unwrap(), [host("a.example"), Right::OwnPrograms]);
        rights.decide(&id, &[(host("a.example"), Decision::Allowed)]).unwrap();
        assert_eq!(first.join().unwrap(), Ok(()));
        assert_eq!(requests.recv().unwrap(), [Right::OwnPrograms]);
        rights.decide(&id, &[(Right::OwnPrograms, Decision::Refused)]).unwrap();
        assert_eq!(second.join().unwrap(), Err(Denied::Refused(Right::OwnPrograms)));
        assert_eq!(requests.recv().unwrap(), []);

        let (again, silent) = super::tests::rights(file);
        assert_eq!(
            again.need(&id, host("a.example"), &cancel),
            Ok(()),
            "kept for the next start"
        );
        assert!(again.need(&id, Right::OwnPrograms, &cancel).is_err());
        assert!(silent.try_recv().is_err(), "nothing decided is asked again");
        let other = ExtensionId::new("oak").unwrap();
        assert_eq!(
            again.decision(&other, &host("a.example")),
            None,
            "each extension has its own"
        );
    }

    #[test]
    fn a_closed_dialog_and_a_stopped_extension_end_the_wait_and_a_forgotten_right_is_asked_again() {
        let dir = ide_core::testing::scratch("rights-end");
        let (rights, requests) = rights(dir.join("rights.json"));
        let (id, cancel) = (ExtensionId::new("birch").unwrap(), Cancel::new());
        let closed = need(&rights, &id, host("a.example"), &cancel);
        requests.recv().unwrap();
        rights.dismiss(&id);
        assert_eq!(closed.join().unwrap(), Err(Denied::Unanswered(host("a.example"))));
        assert_eq!(requests.recv().unwrap(), []);

        let stopped = need(&rights, &id, host("a.example"), &cancel);
        requests.recv().unwrap();
        cancel.cancel();
        assert_eq!(stopped.join().unwrap(), Err(Denied::Cancelled));
        assert_eq!(requests.recv().unwrap(), []);

        rights.decide(&id, &[(host("a.example"), Decision::Allowed)]).unwrap();
        rights.forget(&id, Some(&host("a.example"))).unwrap();
        assert_eq!(rights.decision(&id, &host("a.example")), None);
    }
}
