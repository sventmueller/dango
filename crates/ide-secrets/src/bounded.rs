//! Secrets read and written on a lane, so that no caller waits for the keychain longer than it allows: the keychain may
//! first ask the user, as for a build signed anew, or wait for a locked keychain.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use ide_core::lane::{Answer, Lane, contained};
use ide_core::{IgnoringPoison, LockIgnoringPoison};

use zeroize::Zeroizing;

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
    reads: Mutex<Reads>,
    answered: Condvar,
}

#[derive(Default)]
struct Reads {
    states: HashMap<String, State>,
    /// The last write handed out per account, so an earlier write that ends late does not bring its secret back.
    writes: HashMap<String, u64>,
    written: u64,
}

/// What was read or written for an account, wiped when it is forgotten.
type Known = Result<Option<Zeroizing<String>>, SecretError>;

enum State {
    Asking(Vec<Then>),
    Answered(Known),
}

impl Reads {
    fn latest(&self, account: &str, ticket: u64) -> bool {
        self.writes.get(account) == Some(&ticket)
    }
}

fn read_of(known: &Known) -> Read {
    known
        .as_ref()
        .map(|secret| secret.as_ref().map(|secret| secret.to_string()))
        .map_err(Clone::clone)
}

fn known_of(read: Read) -> Known {
    read.map(|secret| secret.map(Zeroizing::new))
}

impl Bounded {
    pub fn new(store: Arc<dyn SecretStore>) -> Bounded {
        Bounded::on(&KEYCHAIN, store)
    }

    /// The secrets of `store`, asked for on `lane`, as a test keeps a store that holds its answers back apart.
    fn on(lane: &'static Lane, store: Arc<dyn SecretStore>) -> Bounded {
        Bounded(Arc::new(Kept {
            lane,
            store,
            reads: Mutex::new(Reads::default()),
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
            match reads.states.get(account) {
                Some(State::Answered(known)) => return Some(read_of(known)),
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
        if let Some(State::Asking(waiting)) = reads.states.get_mut(account) {
            waiting.push(Box::new(then));
            return;
        }
        drop(reads);
        then();
    }

    /// Keeps `secret` for `account`, or forgets the one kept for `None`, waiting at most `limit` for the keychain: its
    /// answer, else `None`, when the change counts as made and a later refusal is reported.
    pub fn write(&self, account: &str, secret: Option<&str>, limit: Duration) -> Option<Result<(), SecretError>> {
        let account = account.to_string();
        let secret = secret.map(|secret| Zeroizing::new(secret.to_string()));
        let ticket = self.0.issue(&account);
        let kept = Arc::clone(&self.0);
        let job = {
            let (account, secret) = (account.clone(), secret.clone());
            move || {
                let written = match &secret {
                    Some(secret) => kept.store.set(&account, secret),
                    None => kept.store.delete(&account),
                };
                kept.settle(&account, ticket, written.is_ok().then_some(secret));
                written
            }
        };
        match self.0.lane.ask_within(limit, job) {
            Ok(Answer::Now(written)) => Some(written.unwrap_or_else(|| Err(broken()))),
            Ok(Answer::Later(pending)) => {
                self.0.settle(&account, ticket, Some(secret));
                let kept = Arc::clone(&self.0);
                pending.then(move |written| {
                    if let Some(Ok(())) = written {
                        return;
                    }
                    ide_core::diag::report("writing to the keychain", format!("{account}: {written:?}"));
                    kept.settle(&account, ticket, None);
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
        if reads.states.contains_key(account) {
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
            Ok(()) => drop(reads.states.insert(account.to_string(), State::Asking(Vec::new()))),
            Err(refused) => {
                ide_core::diag::report("reading from the keychain", format!("its lane refused: {refused:?}"));
            }
        }
    }

    /// Takes in what the lane read; a secret written meanwhile stays.
    fn answer(&self, account: &str, read: Read) {
        let waiting = {
            let mut reads = self.reads.lock_ignoring_poison();
            match reads.states.get_mut(account) {
                Some(State::Asking(waiting)) => {
                    let waiting = std::mem::take(waiting);
                    reads
                        .states
                        .insert(account.to_string(), State::Answered(known_of(read)));
                    waiting
                }
                Some(State::Answered(_)) | None => return,
            }
        };
        self.tell(waiting);
    }

    /// A ticket for a write of `account`, which supersedes every earlier one.
    fn issue(&self, account: &str) -> u64 {
        let mut reads = self.reads.lock_ignoring_poison();
        reads.written += 1;
        let ticket = reads.written;
        reads.writes.insert(account.to_string(), ticket);
        ticket
    }

    /// Takes in what write `ticket` left for `account`, the secret or none kept, or that it is unclear for `None`; a
    /// write superseded meanwhile changes nothing, as the later one settles it.
    fn settle(&self, account: &str, ticket: u64, written: Option<Option<Zeroizing<String>>>) {
        let mut reads = self.reads.lock_ignoring_poison();
        if !reads.latest(account, ticket) {
            return;
        }
        let before = match written {
            Some(secret) => reads.states.insert(account.to_string(), State::Answered(Ok(secret))),
            // On the lane's one thread a read still under way was asked after the write, so it reads what the store kept.
            None if matches!(reads.states.get(account), Some(State::Answered(_))) => reads.states.remove(account),
            None => None,
        };
        drop(reads);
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
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, Sender, channel};

    use super::*;
    use crate::Memory;

    /// A keychain that answers each question once `open` is sent to, counting the questions and the writes begun, or
    /// refuses at once; a delete waits too once `deletes_wait` is set.
    struct Slow {
        asked: AtomicUsize,
        begun: AtomicUsize,
        opened: Mutex<Receiver<()>>,
        refuses: bool,
        deletes_wait: AtomicBool,
        kept: Memory,
    }

    impl Slow {
        fn new(refuses: bool) -> (Arc<Slow>, Sender<()>) {
            let (open, opened) = channel();
            let slow = Slow {
                asked: AtomicUsize::new(0),
                begun: AtomicUsize::new(0),
                opened: Mutex::new(opened),
                refuses,
                deletes_wait: AtomicBool::new(false),
                kept: Memory::default(),
            };
            (Arc::new(slow), open)
        }

        /// Waits until the lane began write `n`, which on its one thread means the writes before it ended.
        fn wait_begun(&self, n: usize) {
            let deadline = Instant::now() + Duration::from_secs(10);
            while self.begun.load(Ordering::SeqCst) < n {
                assert!(Instant::now() < deadline, "the keychain was not written to");
                std::thread::yield_now();
            }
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
            self.begun.fetch_add(1, Ordering::SeqCst);
            let _ = self.opened.lock_ignoring_poison().recv();
            self.kept.set(account, secret)
        }

        fn delete(&self, account: &str) -> Result<(), SecretError> {
            self.begun.fetch_add(1, Ordering::SeqCst);
            if self.deletes_wait.load(Ordering::SeqCst) {
                let _ = self.opened.lock_ignoring_poison().recv();
            }
            self.kept.delete(account)
        }

        fn turn(&self, account: &str) -> crate::Turn<'_> {
            self.kept.turn(account)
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

    #[test]
    fn a_read_answered_after_a_write_does_not_bring_the_old_secret_back() {
        static LANE: Lane = Lane::new("test-bounded-read-then-write", 1, 8);
        let (slow, open) = Slow::new(false);
        slow.kept.set("a", "old").unwrap();
        let store: Arc<dyn SecretStore> = slow.clone();
        let secrets = Bounded::on(&LANE, store);
        let short = Duration::from_millis(50);
        assert_eq!(secrets.get("a", Some(short)), None, "the read waits for the keychain");
        assert_eq!(
            secrets.write("a", Some("new"), short),
            None,
            "the write waits behind it"
        );
        open.send(()).unwrap();
        let (told, heard) = channel();
        secrets.when("a", move || told.send(()).unwrap());
        heard.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(slow.asked.load(Ordering::SeqCst), 1);
        assert_eq!(secrets.get("a", Some(Duration::ZERO)), Some(Ok(Some("new".into()))));
        open.send(()).unwrap();
        assert_eq!(secrets.get("a", Some(Duration::ZERO)), Some(Ok(Some("new".into()))));
    }

    #[test]
    fn a_superseded_write_that_ends_late_undoes_neither_a_replace_nor_a_delete() {
        static LANE: Lane = Lane::new("test-bounded-superseded", 1, 8);
        let (slow, open) = Slow::new(false);
        slow.deletes_wait.store(true, Ordering::SeqCst);
        let store: Arc<dyn SecretStore> = slow.clone();
        let secrets = Bounded::on(&LANE, store);
        let short = Duration::from_millis(50);
        assert_eq!(secrets.write("a", Some("1"), short), None);
        assert_eq!(secrets.write("a", Some("2"), short), None);
        assert_eq!(secrets.write("b", Some("1"), short), None);
        assert_eq!(secrets.write("b", None, short), None);
        open.send(()).unwrap();
        slow.wait_begun(2);
        assert_eq!(
            secrets.get("a", Some(Duration::ZERO)),
            Some(Ok(Some("2".into()))),
            "replace undone"
        );
        open.send(()).unwrap();
        open.send(()).unwrap();
        slow.wait_begun(4);
        assert_eq!(secrets.get("b", Some(Duration::ZERO)), Some(Ok(None)), "delete undone");
        open.send(()).unwrap();
        assert_eq!(secrets.get("a", Some(Duration::ZERO)), Some(Ok(Some("2".into()))));
        assert_eq!(secrets.get("b", Some(Duration::ZERO)), Some(Ok(None)));
        assert_eq!(
            slow.asked.load(Ordering::SeqCst),
            0,
            "every answer came from the writes"
        );
    }
}
