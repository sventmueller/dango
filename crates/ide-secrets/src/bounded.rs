//! Secrets read and written on a lane, so that no caller waits for the keychain longer than it allows: the keychain may
//! first ask the user, as for a build signed anew, or wait for a locked keychain.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use ide_core::lane::{Answer, Lane, contained};
use ide_core::{IgnoringPoison, LockIgnoringPoison};

use crate::{SecretError, SecretStore};

/// What reading an account's secret gave: the secret, none kept, or the keychain's refusal.
pub type Read = Result<Option<String>, SecretError>;

/// One thread, so the keychain asks the user one question at a time.
static KEYCHAIN: Lane = Lane::new("ide-keychain", 1, 32);

/// The lane the keychain is asked on, for callers that ask it themselves and must not ask two questions at once.
pub fn keychain_lane() -> &'static Lane {
    &KEYCHAIN
}

type Then = Box<dyn FnOnce() + Send>;

/// The secrets of a store, each read once per session on a lane; what was read, none kept and a refusal alike stay.
///
/// ```
/// use std::sync::Arc;
/// use std::time::Duration;
///
/// use ide_secrets::{Bounded, Memory};
///
/// let secrets = Bounded::new(Arc::new(Memory::default()));
/// let limit = Duration::from_secs(5);
/// assert_eq!(secrets.write("dictation.openai", Some("sk-test"), limit), Some(Ok(())));
/// assert_eq!(secrets.get("dictation.openai", Some(limit)), Some(Ok(Some("sk-test".into()))));
/// ```
pub struct Bounded(Arc<Kept>);

struct Kept {
    lane: &'static Lane,
    store: Arc<dyn SecretStore>,
    reads: Mutex<HashMap<String, State>>,
    answered: Condvar,
}

enum State {
    Asking(Vec<Then>),
    Answered(Read),
}

impl Bounded {
    /// The secrets of `store`.
    pub fn new(store: Arc<dyn SecretStore>) -> Bounded {
        Bounded::on(&KEYCHAIN, store)
    }

    /// The secrets of `store`, asked for on `lane`, as a test keeps a store that holds its answers back apart.
    fn on(lane: &'static Lane, store: Arc<dyn SecretStore>) -> Bounded {
        Bounded(Arc::new(Kept {
            lane,
            store,
            reads: Mutex::new(HashMap::new()),
            answered: Condvar::new(),
        }))
    }

    /// The secret of `account`, waiting at most `limit` for the keychain, without a limit for `None`; `None` while it
    /// has not answered.
    pub fn get(&self, account: &str, limit: Option<Duration>) -> Option<Read> {
        let deadline = limit.and_then(|limit| Instant::now().checked_add(limit));
        self.0.ask(account);
        let mut reads = self.0.reads.lock_ignoring_poison();
        loop {
            match reads.get(account) {
                Some(State::Answered(read)) => return Some(read.clone()),
                Some(State::Asking(_)) => {}
                None => return None,
            }
            reads = match deadline {
                Some(deadline) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return None;
                    }
                    self.0.answered.wait_timeout(reads, left).ignoring_poison().0
                }
                None => {
                    ide_core::main_guard::blocking("the keychain");
                    self.0.answered.wait(reads).ignoring_poison()
                }
            };
        }
    }

    /// Runs `then` once the keychain answered for `account`: right here if it did, else on the lane.
    pub fn when(&self, account: &str, then: impl FnOnce() + Send + 'static) {
        self.0.ask(account);
        let mut reads = self.0.reads.lock_ignoring_poison();
        if let Some(State::Asking(waiting)) = reads.get_mut(account) {
            waiting.push(Box::new(then));
            return;
        }
        drop(reads);
        then();
    }

    /// Keeps `secret` for `account`, or forgets the one kept for `None`, waiting at most `limit` for the keychain: its
    /// answer, else `None`, when the change counts as made and a later refusal is reported.
    pub fn write(&self, account: &str, secret: Option<&str>, limit: Duration) -> Option<Result<(), SecretError>> {
        let (account, secret) = (account.to_string(), secret.map(str::to_string));
        let kept = Arc::clone(&self.0);
        let job = {
            let (account, secret) = (account.clone(), secret.clone());
            move || {
                let written = match &secret {
                    Some(secret) => kept.store.set(&account, secret),
                    None => kept.store.delete(&account),
                };
                if written.is_ok() {
                    kept.remember(&account, Ok(secret));
                }
                written
            }
        };
        match self.0.lane.ask_within(limit, job) {
            Ok(Answer::Now(written)) => Some(written.unwrap_or_else(|| Err(broken()))),
            Ok(Answer::Later(pending)) => {
                self.0.remember(&account, Ok(secret));
                let kept = Arc::clone(&self.0);
                pending.then(move |written| {
                    if let Some(Ok(())) = written {
                        return;
                    }
                    ide_core::diag::report("writing to the keychain", format!("{account}: {written:?}"));
                    kept.reads.lock_ignoring_poison().remove(&account);
                });
                None
            }
            Err(refused) => {
                ide_core::diag::report("writing to the keychain", format!("its lane refused: {refused:?}"));
                Some(Err(broken()))
            }
        }
    }
}

impl Kept {
    /// Has the lane read `account` unless that was asked already.
    fn ask(self: &Arc<Self>, account: &str) {
        let mut reads = self.reads.lock_ignoring_poison();
        if reads.contains_key(account) {
            return;
        }
        let (kept, asked) = (Arc::clone(self), account.to_string());
        let queued = self.lane.try_run(move || {
            let read = contained(|| kept.store.get(&asked)).unwrap_or_else(|| Err(broken()));
            if let Err(error) = &read {
                ide_core::diag::report(
                    "reading from the keychain",
                    format!("{asked}: {error}; not asked again until the app starts anew"),
                );
            }
            kept.answer(&asked, read);
        });
        match queued {
            Ok(()) => drop(reads.insert(account.to_string(), State::Asking(Vec::new()))),
            Err(refused) => {
                ide_core::diag::report("reading from the keychain", format!("its lane refused: {refused:?}"));
            }
        }
    }

    /// Takes in what the lane read; a secret written meanwhile stays.
    fn answer(&self, account: &str, read: Read) {
        let waiting = {
            let mut reads = self.reads.lock_ignoring_poison();
            match reads.get_mut(account) {
                Some(State::Asking(waiting)) => {
                    let waiting = std::mem::take(waiting);
                    reads.insert(account.to_string(), State::Answered(read));
                    waiting
                }
                Some(State::Answered(_)) | None => return,
            }
        };
        self.tell(waiting);
    }

    fn remember(&self, account: &str, read: Read) {
        let before = self
            .reads
            .lock_ignoring_poison()
            .insert(account.to_string(), State::Answered(read));
        if let Some(State::Asking(waiting)) = before {
            self.tell(waiting);
        }
    }

    fn tell(&self, waiting: Vec<Then>) {
        self.answered.notify_all();
        for then in waiting {
            then();
        }
    }
}

/// What a panic of the store or a lane without a thread leaves.
fn broken() -> SecretError {
    SecretError {
        status: 0,
        message: "the keychain could not be asked".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, Sender, channel};

    use super::*;
    use crate::Memory;

    /// A keychain that answers each question once `open` is sent to, counting the questions, or refuses at once.
    struct Slow {
        asked: AtomicUsize,
        opened: Mutex<Receiver<()>>,
        refuses: bool,
        kept: Memory,
    }

    impl Slow {
        fn new(refuses: bool) -> (Arc<Slow>, Sender<()>) {
            let (open, opened) = channel();
            let slow = Slow {
                asked: AtomicUsize::new(0),
                opened: Mutex::new(opened),
                refuses,
                kept: Memory::default(),
            };
            (Arc::new(slow), open)
        }
    }

    impl SecretStore for Slow {
        fn get(&self, account: &str) -> Read {
            self.asked.fetch_add(1, Ordering::SeqCst);
            if self.refuses {
                return Err(broken());
            }
            let _ = self.opened.lock_ignoring_poison().recv();
            self.kept.get(account)
        }

        fn set(&self, account: &str, secret: &str) -> Result<(), SecretError> {
            let _ = self.opened.lock_ignoring_poison().recv();
            self.kept.set(account, secret)
        }

        fn delete(&self, account: &str) -> Result<(), SecretError> {
            self.kept.delete(account)
        }
    }

    #[test]
    fn reads_and_writes_wait_only_so_long_and_a_secret_is_read_once() {
        static LANE: Lane = Lane::new("test-bounded-slow", 1, 8);
        let (slow, open) = Slow::new(false);
        slow.kept.set("dictation.groq", "gsk_1").unwrap();
        let store: Arc<dyn SecretStore> = slow.clone();
        let secrets = Bounded::on(&LANE, store);
        let started = Instant::now();
        assert_eq!(secrets.get("dictation.groq", Some(Duration::from_millis(50))), None);
        assert_eq!(
            secrets.write("dictation.openai", Some("sk-2"), Duration::from_millis(50)),
            None
        );
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
        assert_eq!(
            secrets.get("dictation.openai", Some(Duration::ZERO)),
            Some(Ok(Some("sk-2".into())))
        );
        let (told, heard) = channel();
        secrets.when("dictation.groq", move || told.send(()).unwrap());
        assert!(heard.try_recv().is_err(), "not before the answer");
        open.send(()).unwrap();
        open.send(()).unwrap();
        heard.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(secrets.get("dictation.groq", None), Some(Ok(Some("gsk_1".into()))));
        assert_eq!(slow.asked.load(Ordering::SeqCst), 1);
        assert_eq!(
            secrets.write("dictation.openai", None, Duration::from_secs(5)),
            Some(Ok(()))
        );
        assert_eq!(secrets.get("dictation.openai", Some(Duration::ZERO)), Some(Ok(None)));
    }

    #[test]
    fn a_refused_read_is_kept() {
        static LANE: Lane = Lane::new("test-bounded-refused", 1, 8);
        let (slow, _open) = Slow::new(true);
        let store: Arc<dyn SecretStore> = slow.clone();
        let secrets = Bounded::on(&LANE, store);
        for _ in 0..3 {
            assert_eq!(
                secrets.get("dictation.openai", Some(Duration::from_secs(5))),
                Some(Err(broken()))
            );
        }
        assert_eq!(slow.asked.load(Ordering::SeqCst), 1);
    }
}
