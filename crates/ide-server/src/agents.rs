//! The agent sessions the server runs (E291): one thread owns the registry, every call becomes a job on it, and a
//! session lives until a client ends it, not while a window follows it.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use ide_agent_host::notify::{Logged, Notifier};
use ide_core::LockIgnoringPoison;
use ide_process::Supervisor;
use ide_session::{
    Command, HandleCall, HandleReply, PortableLaunch, Registry, Reply as SessionReply, SessionId, SubscriberId,
    UserRule,
};
use ide_wire::{Event, Reply};

use crate::hub::Hub;

mod asking;
mod checkpoints;
mod git;
mod watch;

type Job = Box<dyn FnOnce(&mut Book) + Send>;

/// Where the threads of sessions go, each with its session's number.
pub(crate) type Threads = Box<dyn FnOnce(Vec<(u64, ide_thread::Thread)>) + Send>;

/// Where an answer goes once the registry's thread has it.
pub(crate) type Answer = Box<dyn FnOnce(Reply) + Send>;

/// How the server tells the user that an agent finished or waits while no Mac client is connected.
type SharedNotifier = Arc<Mutex<Arc<dyn Notifier>>>;

/// The checkpoints of one session with the folder they are of.
pub(crate) struct Kept {
    pub(crate) folder: std::path::PathBuf,
    pub(crate) checkpoints: Vec<ide_git::Checkpoint>,
    /// The name its checkpoints are kept under in git, which outlives the server's memory of them.
    pub(crate) thread: Option<String>,
}

/// The registry with what the server keeps beside it.
struct Book {
    registry: Registry,
    /// The server's own subscriber of every session, which keeps it alive while no client follows it.
    keepers: HashMap<SessionId, SubscriberId>,
    /// The subscribers each client holds, dropped when it goes away.
    followers: HashMap<u64, HashSet<(SessionId, SubscriberId)>>,
    /// How each session started, so a released one starts again.
    launches: HashMap<SessionId, PortableLaunch>,
    watches: HashMap<SessionId, watch::Watched>,
    parked: HashMap<SessionId, watch::Parked>,
    /// The checkpoints each session took, as its feed told them.
    checkpoints: HashMap<SessionId, Vec<ide_git::Checkpoint>>,
    hub: Weak<Hub>,
    jobs: Sender<Job>,
    notifier: SharedNotifier,
    finishes: Finishes,
    /// The login shell's environment, once a remote workspace's session needed it.
    login: Option<Vec<(String, String)>>,
}

/// How often each session finished (E285), by number, which the iPhone's notices count.
type Finishes = Arc<Mutex<HashMap<u64, u64>>>;

/// The server's sessions, started on the first session call.
pub(crate) struct Agents {
    hub: Weak<Hub>,
    jobs: OnceLock<Mutex<Sender<Job>>>,
    notifier: SharedNotifier,
    finishes: Finishes,
    /// Lives as long as the process, as the checkpoint store wants its git source.
    git: &'static git::LoginGit,
}

impl Agents {
    pub(crate) fn new(hub: Weak<Hub>) -> Agents {
        Agents {
            hub,
            jobs: OnceLock::new(),
            notifier: Arc::new(Mutex::new(Arc::new(Logged))),
            finishes: Arc::default(),
            git: Box::leak(Box::default()),
        }
    }

    /// The git the checkpoints of the server's sessions are read and restored with.
    pub(crate) fn git(&self) -> &'static dyn ide_agent_host::checkpoints::GitSource {
        self.git
    }

    /// The login shell's environment, as the server's git and the CI's `gh` and `glab` take it.
    pub(crate) fn login_environment(&self) -> Vec<(String, String)> {
        self.git.environment()
    }

    /// How often session `id` finished since the server started it.
    pub(crate) fn finished(&self, id: u64) -> u64 {
        self.finishes.lock_ignoring_poison().get(&id).copied().unwrap_or(0)
    }

    /// Posts `notice` as the server's sessions post theirs.
    pub(crate) fn post_notice(&self, notice: &ide_agent_host::notify::Notice) {
        let notifier = Arc::clone(&self.notifier.lock_ignoring_poison());
        notifier.post(notice);
    }

    /// Posts the notices of the server's sessions through `notifier` from now on; the log takes them until then.
    pub(crate) fn set_notifier(&self, notifier: Arc<dyn Notifier>) {
        *self.notifier.lock_ignoring_poison() = notifier;
    }

    fn post(&self, job: Job) {
        let jobs = self.jobs.get_or_init(|| {
            Mutex::new(spawn(
                self.hub.clone(),
                Arc::clone(&self.notifier),
                Arc::clone(&self.finishes),
            ))
        });
        let _ = jobs.lock_ignoring_poison().send(job);
    }

    /// Starts the session `launch` describes, whose requests all go to the user; the answer carries the session's
    /// number or why it did not start.
    pub(crate) fn start(&self, launch: String, answer: Answer) {
        let portable = match serde_json::from_str::<PortableLaunch>(&launch) {
            Ok(portable) => portable,
            Err(error) => return answer(refused(&format!("not a launch: {error}"))),
        };
        self.post(Box::new(move |book| {
            let started = asking::launch(portable.clone(), &book.hub, &mut book.login)
                .and_then(|launch| book.registry.start(launch, Box::new(UserRule)));
            if let Ok(session) = started {
                book.launches.insert(session, portable);
                watch::keep(book, session);
            }
            answer(Reply::Answer(serde_json::to_string(&started.map(SessionId::get)).ok()));
        }));
    }

    /// Runs `command` on the session for `client`, remembering the subscribers the client takes.
    pub(crate) fn command(&self, client: u64, id: u64, command: String, answer: Answer) {
        let command: Command = match serde_json::from_str(&command) {
            Ok(command) => command,
            Err(error) => return answer(refused(&format!("not a session command: {error}"))),
        };
        self.post(Box::new(move |book| {
            let session = SessionId::new(id);
            // Reading the thread, as the iPhone bridge does every round, leaves a released session asleep.
            if let Some(parked) = book.parked.get(&session) {
                let asleep = match &command {
                    Command::Thread => parked.thread().map(|thread| SessionReply::Thread(Box::new(thread))),
                    // What the agent offers waits until it runs again, which reading it must not cause.
                    Command::Offer => Some(SessionReply::Offer(None)),
                    Command::Settings => Some(SessionReply::Settings(None)),
                    _ => None,
                };
                if let Some(reply) = asleep {
                    return answer(Reply::Answer(serde_json::to_string(&reply).ok()));
                }
            }
            watch::wake(book, session);
            let there = book.launches.get(&session).and_then(|launch| launch.there.clone());
            let command = match (command, there) {
                (Command::Send(prompt), Some(there)) => Command::Send(on_this_machine(prompt, there)),
                (command, _) => command,
            };
            let unsubscribed = match &command {
                Command::Unsubscribe(subscriber) => Some(*subscriber),
                _ => None,
            };
            let reply = book.registry.get_mut(session).map(|driver| driver.apply(command));
            let followed = book.followers.entry(client).or_default();
            if let Some(SessionReply::Subscribed {
                subscriber: Some(subscriber),
                ..
            }) = &reply
            {
                followed.insert((session, *subscriber));
            }
            if let Some(subscriber) = unsubscribed {
                followed.remove(&(session, subscriber));
            }
            answer(Reply::Answer(
                reply.and_then(|reply| serde_json::to_string(&reply).ok()),
            ));
        }));
    }

    /// Runs `call` on the session's handle; the answer comes once the agent replied, from whichever thread it does.
    /// A released session tells its agent's id without starting again.
    pub(crate) fn handle(&self, id: u64, call: String, answer: Answer) {
        let call: HandleCall = match serde_json::from_str(&call) {
            Ok(call) => call,
            Err(error) => return answer(refused(&format!("not a handle call: {error}"))),
        };
        self.post(Box::new(move |book| {
            let session = SessionId::new(id);
            if let (HandleCall::SessionId, Some(parked)) = (&call, book.parked.get(&session)) {
                let reply = HandleReply::Text(parked.session_id());
                return answer(Reply::Answer(serde_json::to_string(&reply).ok()));
            }
            watch::wake(book, session);
            let Some(driver) = book.registry.get(session) else {
                return answer(Reply::Answer(None));
            };
            call.run(
                driver,
                Box::new(move |reply: Option<HandleReply>| {
                    answer(Reply::Answer(
                        reply.and_then(|reply| serde_json::to_string(&reply).ok()),
                    ));
                }),
            );
        }));
    }

    /// Ends the session and lets it go.
    pub(crate) fn end(&self, id: u64, answer: Answer) {
        self.post(Box::new(move |book| {
            let session = SessionId::new(id);
            if let Some(mut driver) = book.registry.remove(session) {
                driver.stop();
            }
            book.keepers.remove(&session);
            book.launches.remove(&session);
            book.watches.remove(&session);
            book.parked.remove(&session);
            book.checkpoints.remove(&session);
            for followed in book.followers.values_mut() {
                followed.retain(|(followed, _)| *followed != session);
            }
            answer(Reply::Done);
        }));
    }

    /// The sessions the server runs, the released ones included.
    pub(crate) fn list(&self, answer: Answer) {
        self.post(Box::new(move |book| {
            let mut ids: Vec<u64> = (book.registry.ids().into_iter())
                .chain(book.parked.keys().copied())
                .map(SessionId::get)
                .collect();
            ids.sort_unstable();
            answer(Reply::Sessions(ids));
        }));
    }

    /// The threads of the sessions `ids` names, or of all sessions without `ids`, handed over without serializing them;
    /// a parked session gives its last thread and stays asleep.
    pub(crate) fn threads(&self, ids: Option<Vec<u64>>, done: Threads) {
        self.post(Box::new(move |book| {
            let ids = ids.unwrap_or_else(|| {
                let mut all: Vec<u64> = (book.registry.ids().into_iter())
                    .chain(book.parked.keys().copied())
                    .map(SessionId::get)
                    .collect();
                all.sort_unstable();
                all
            });
            let threads = (ids.into_iter())
                .filter_map(|id| {
                    let session = SessionId::new(id);
                    let thread = match book.parked.get(&session) {
                        Some(parked) => parked.thread(),
                        None => book.registry.get(session).map(|driver| driver.thread().clone()),
                    };
                    thread.map(|thread| (id, thread))
                })
                .collect();
            done(threads);
        }));
    }

    /// The folder of session `id` and the checkpoints it took, newest first; `None` for a session the server does not
    /// run.
    pub(crate) fn checkpoints(&self, id: u64, done: Box<dyn FnOnce(Option<Kept>) + Send>) {
        self.post(Box::new(move |book| {
            let session = SessionId::new(id);
            let thread = book
                .registry
                .get(session)
                .map(|driver| driver.thread().id().to_string());
            let kept = book.launches.get(&session).map(|launch| Kept {
                folder: launch.folder.clone(),
                checkpoints: checkpoints::newest_first(book.checkpoints.get(&session)),
                thread,
            });
            done(kept);
        }));
    }

    /// Drops the subscribers of a client that went away, whose sessions keep running.
    pub(crate) fn forget(&self, client: u64) {
        if self.jobs.get().is_none() {
            return;
        }
        self.post(Box::new(move |book| {
            for (session, subscriber) in book.followers.remove(&client).unwrap_or_default() {
                if let Some(driver) = book.registry.get_mut(session) {
                    driver.apply(Command::Unsubscribe(subscriber));
                }
            }
        }));
    }
}

/// The registry's thread; its own wake posts the flush back onto it, at most once per session until it ran.
fn spawn(hub: Weak<Hub>, notifier: SharedNotifier, finishes: Finishes) -> Sender<Job> {
    let (jobs, inbox) = mpsc::channel::<Job>();
    let poster = Mutex::new(jobs.clone());
    let pending: Arc<Mutex<HashSet<SessionId>>> = Arc::default();
    let woken = hub.clone();
    let wake = move |session: SessionId| {
        if !pending.lock_ignoring_poison().insert(session) {
            return;
        }
        let pending = Arc::clone(&pending);
        let hub = woken.clone();
        let _ = poster.lock_ignoring_poison().send(Box::new(move |book: &mut Book| {
            pending.lock_ignoring_poison().remove(&session);
            flush(book, session, &hub);
        }));
    };
    let book_jobs = jobs.clone();
    let spawned = std::thread::Builder::new().name("server-agents".into()).spawn(move || {
        let mut book = Book {
            registry: Registry::new(Supervisor::global().clone(), Arc::new(wake))
                .numbered_after(ide_wire::SERVER_SESSIONS),
            keepers: HashMap::new(),
            followers: HashMap::new(),
            launches: HashMap::new(),
            watches: HashMap::new(),
            parked: HashMap::new(),
            checkpoints: HashMap::new(),
            hub,
            jobs: book_jobs,
            notifier,
            finishes,
            login: None,
        };
        watch::consider_parking(&mut book);
        for job in inbox {
            job(&mut book);
        }
    });
    if let Err(error) = spawned {
        ide_core::diag::report("server", format!("cannot start the agents: {error}"));
    }
    jobs
}

fn flush(book: &mut Book, session: SessionId, hub: &Weak<Hub>) {
    book.registry.flush(session);
    let taken = match (book.keepers.get(&session), book.registry.get_mut(session)) {
        (Some(keeper), Some(driver)) => driver.take(*keeper),
        _ => None,
    };
    if let Some(batch) = taken {
        checkpoints::heard(book, session, &batch.signals);
    }
    watch::observe(book, session);
    if let Some(hub) = hub.upgrade() {
        hub.broadcast(&Event::SessionFed { id: session.get() });
    }
}

/// `prompt` of a remote workspace's client with the unsaved buffers it names as this machine names their files;
/// one outside the workspace's folder stays behind.
fn on_this_machine(
    mut prompt: ide_session::Prompt,
    (here, there): (std::path::PathBuf, std::path::PathBuf),
) -> ide_session::Prompt {
    let map = ide_core::path_map::PathMap::new(here, there);
    prompt.buffers.retain_mut(|(path, _)| match map.to_there(path) {
        Some(moved) => {
            *path = moved;
            true
        }
        None => false,
    });
    prompt
}

fn refused(reason: &str) -> Reply {
    Reply::Refused {
        reason: reason.to_string(),
    }
}
