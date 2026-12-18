//! The agent sessions the server runs (E291): one thread owns the registry, every call becomes a job on it, and a
//! session lives until a client ends it, not while a window follows it.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use ide_agent_host::notify::{Logged, Notifier};
use ide_core::LockIgnoringPoison;
use ide_session::{
    Command, HandleCall, HandleReply, PortableLaunch, Registry, Reply as SessionReply, SessionId, SubscriberId,
    UserRule,
};
use ide_wire::{Event, Reply};

use crate::hub::Hub;

mod asking;
mod calls;
mod checkpoints;
mod choice;
mod git;
mod kept;
mod once;
mod queue;
mod waiting;
mod watch;
mod worker;

pub(crate) use kept::{count_prints, print, print_of};
pub(crate) use queue::UNKNOWN;

/// Whether a request was refused for `reason` that passes, so it did not run and may come again under its id.
pub(crate) fn passing(reason: &str) -> bool {
    [kept::FULL, kept::UNKEPT, once::FULL, once::UNKEPT, queue::BUSY].contains(&reason)
}
use queue::{Kind, Pending, Poster, Queue, Queued};

type Job = Box<dyn FnOnce(&mut Book) + Send>;

/// Where the threads of sessions go, each with its session's number.
pub(crate) type Threads = Box<dyn FnOnce(Vec<(u64, ide_thread::Thread)>) + Send>;

/// Where an answer goes once the registry's thread has it.
pub(crate) type Answer = Box<dyn FnOnce(Reply) + Send>;

/// Why a released session's command was not run: it did not start again, and stays released.
pub(crate) const NOT_WOKEN: &str = "the released session did not start again";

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
    /// The model and effort new sessions still wait to be offered (E420).
    choices: HashMap<SessionId, choice::Wanted>,
    hub: Weak<Hub>,
    jobs: Poster,
    notifier: SharedNotifier,
    finishes: Finishes,
    /// The login shell's environment, once a remote workspace's session needed it.
    login: Option<Vec<(String, String)>>,
    /// Which book of the registry's thread this is, so the timers of a failed one do not reach it.
    generation: u64,
    /// The highest session number any book gave.
    numbered: Arc<AtomicU64>,
    /// The prompts answered for that wait for their agent (C1).
    kept: Arc<Mutex<kept::Kept>>,
}

/// How long a question about the sessions' threads waits by default.
const PATIENCE_MS: u64 = 5_000;

/// How often each session finished (E285), by number, which the iPhone's notices count.
type Finishes = Arc<Mutex<HashMap<u64, u64>>>;

/// The server's sessions, started on the first session call.
pub(crate) struct Agents {
    hub: Weak<Hub>,
    /// The queue of the registry's thread, started again on the next call once it closed or did not start.
    worker: Mutex<Option<Arc<Queue>>>,
    spawner: worker::Spawner,
    notifier: SharedNotifier,
    finishes: Finishes,
    numbered: Arc<AtomicU64>,
    /// Lives as long as the process, as the checkpoint store wants its git source.
    git: &'static git::LoginGit,
    /// How long a question about the sessions' threads waits for the registry's thread, in milliseconds.
    patience: AtomicU64,
    /// The calls clients sent under ids of their own (E424, E428).
    once: Arc<once::Once>,
    /// The prompts answered for that wait for their agent (C1).
    kept: Arc<Mutex<kept::Kept>>,
    /// The thread that starts the tabs whose prompts waited over a restart.
    resuming: Mutex<Option<std::thread::JoinHandle<()>>>,
}

/// Ends the session and lets go of everything the book holds of it.
fn end_session(book: &mut Book, session: SessionId) {
    if let Some(hub) = book.hub.upgrade() {
        hub.tabs().session_ended(session.get());
    }
    if let Some(mut driver) = book.registry.remove(session) {
        driver.stop();
    }
    kept::lock(&book.kept).ended(session.get());
    book.keepers.remove(&session);
    book.launches.remove(&session);
    book.watches.remove(&session);
    book.parked.remove(&session);
    book.checkpoints.remove(&session);
    book.choices.remove(&session);
    for followed in book.followers.values_mut() {
        followed.retain(|(followed, _)| *followed != session);
    }
}

impl Agents {
    pub(crate) fn new(hub: Weak<Hub>) -> Agents {
        Agents {
            hub,
            worker: Mutex::default(),
            spawner: worker::thread,
            notifier: Arc::new(Mutex::new(Arc::new(Logged))),
            finishes: Arc::default(),
            numbered: Arc::default(),
            git: Box::leak(Box::default()),
            patience: AtomicU64::new(PATIENCE_MS),
            once: Arc::default(),
            kept: Arc::default(),
            resuming: Mutex::default(),
        }
    }

    /// Writes the ends of the calls clients sent once that wait for the disk, as before the server ends.
    pub(crate) fn flush_once(&self) {
        self.once.flush();
    }

    /// Keeps the calls clients sent under ids of their own in `file` from now on, `now` in milliseconds since 1970.
    pub(crate) fn keep_once_in(&self, file: std::path::PathBuf, now: f64) {
        self.once.keep_in(file, now);
    }

    /// The hub the sessions belong to, for work that outlives the call that started it.
    pub(crate) fn hub(&self) -> Weak<Hub> {
        Weak::clone(&self.hub)
    }

    /// How long a question about the sessions' threads waits for the registry's thread before it counts as unanswered.
    pub(crate) fn patience(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.patience.load(Ordering::Relaxed))
    }

    #[cfg(test)]
    pub(crate) fn set_patience(&self, patience: std::time::Duration) {
        let millis = u64::try_from(patience.as_millis()).unwrap_or(u64::MAX);
        self.patience.store(millis, Ordering::Relaxed);
    }

    /// Holds the registry's thread in a job until the returned sender is dropped.
    #[cfg(test)]
    pub(crate) fn hold(&self) -> std::sync::mpsc::Sender<()> {
        let (release, gate) = std::sync::mpsc::channel::<()>();
        let (started, running) = std::sync::mpsc::channel();
        self.post(Queued::plain(
            Kind::Internal,
            Box::new(move |_| {
                let _ = started.send(());
                let _ = gate.recv();
            }),
        ));
        (running.recv_timeout(std::time::Duration::from_secs(10))).expect("the registry's thread runs");
        release
    }

    /// The git the checkpoints of the server's sessions are read and restored with.
    pub(crate) fn git(&self) -> &'static dyn ide_agent_host::checkpoints::GitSource {
        self.git
    }

    /// The login shell's environment, as the server's git and the CI's `gh` and `glab` take it.
    pub(crate) fn login_environment(&self) -> Vec<(String, String)> {
        self.git.environment()
    }

    /// Takes `env` as the login shell's environment from now on, for tests.
    #[cfg(test)]
    pub(crate) fn assume_login_environment(&self, env: Vec<(String, String)>) {
        self.git.assume(env);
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

    /// Hands `job` to the registry's thread, starting one where none runs; a job it does not take is refused.
    fn post(&self, job: Queued) {
        let queue = {
            let mut worker = self.worker.lock_ignoring_poison();
            match worker.as_ref().filter(|queue| !queue.is_closed()) {
                Some(queue) => Arc::clone(queue),
                None => match worker::start(self.setup(), self.spawner) {
                    Ok(queue) => Arc::clone(worker.insert(queue)),
                    Err(error) => {
                        ide_core::diag::report("server", format!("cannot start the agents: {error}"));
                        return job.refuse(queue::NO_WORKER);
                    }
                },
            }
        };
        if let Err((job, reason)) = queue.push(job) {
            job.refuse(reason);
        }
    }

    fn answered(&self, kind: Kind, answer: Answer, job: impl FnOnce(&mut Book, Pending) + Send + 'static) {
        self.post(Queued::answered(kind, Pending::new(answer), job));
    }

    /// [`Agents::answered`] for a job that works on `session` alone.
    fn answered_of(
        &self,
        session: SessionId,
        kind: Kind,
        answer: Answer,
        job: impl FnOnce(&mut Book, Pending) + Send + 'static,
    ) {
        self.post(Queued::answered(kind, Pending::new(answer), job).of(session));
    }

    fn setup(&self) -> worker::Setup {
        worker::Setup {
            hub: self.hub.clone(),
            notifier: Arc::clone(&self.notifier),
            finishes: Arc::clone(&self.finishes),
            numbered: Arc::clone(&self.numbered),
            kept: Arc::clone(&self.kept),
        }
    }

    /// Starts the session `launch` describes, whose requests all go to the user; the answer carries the session's
    /// number or why it did not start.
    pub(crate) fn start(&self, launch: String, answer: Answer) {
        let portable = match serde_json::from_str::<PortableLaunch>(&launch) {
            Ok(portable) => portable,
            Err(error) => return answer(refused(&format!("not a launch: {error}"))),
        };
        self.run_start(launch.len(), portable, answer);
    }

    fn run_start(&self, bytes: usize, portable: PortableLaunch, answer: Answer) {
        self.answered(Kind::Request(bytes), answer, move |book, answer| {
            let started = asking::launch(portable.clone(), &book.hub, &mut book.login)
                .and_then(|launch| book.registry.start(launch, Box::new(UserRule)));
            if let Ok(session) = started {
                book.numbered.fetch_max(session.get(), Ordering::Relaxed);
                if let Some(hub) = book.hub.upgrade() {
                    hub.tabs().numbered(session.get());
                }
                let place = waiting::place_of(&portable);
                book.launches.insert(session, portable);
                watch::keep(book, session);
                waiting::requeue(book, session, &place);
            }
            answer.send(Reply::Answer(serde_json::to_string(&started.map(SessionId::get)).ok()));
        });
    }

    /// Runs `command` on the session for `client`, remembering the subscribers the client takes.
    pub(crate) fn command(&self, client: u64, id: u64, command: String, answer: Answer) {
        let bytes = command.len();
        let command: Command = match serde_json::from_str(&command) {
            Ok(command) => command,
            Err(error) => return answer(refused(&format!("not a session command: {error}"))),
        };
        self.run_command(client, id, bytes, (command, None), answer);
    }

    /// Runs `command`, a prompt under the call's `key` kept until its agent takes it (C1), on session `id`.
    fn run_command(
        &self,
        client: u64,
        id: u64,
        bytes: usize,
        keyed: (Command, Option<waiting::Keyed>),
        answer: Answer,
    ) {
        let (command, key) = keyed;
        let kind = match command {
            Command::StopTurn | Command::StopTask(_) | Command::Unsubscribe(_) => Kind::Control,
            _ => Kind::Request(bytes),
        };
        let session = SessionId::new(id);
        self.answered_of(session, kind, answer, move |book, answer| {
            // Reading the thread, as the iPhone bridge does every round, leaves a released session asleep.
            if let Some(parked) = book.parked.get(&session) {
                let asleep = match &command {
                    Command::Thread => parked.thread().map(|thread| SessionReply::Thread(Box::new(thread))),
                    // What the agent offered when it was released, as reading it must not start it again.
                    Command::Offer => Some(SessionReply::Offer(parked.offer())),
                    Command::Settings => Some(SessionReply::Settings(parked.settings())),
                    _ => None,
                };
                if let Some(reply) = asleep {
                    return answer.send(Reply::Answer(serde_json::to_string(&reply).ok()));
                }
            }
            if !watch::wake(book, session) && book.parked.contains_key(&session) {
                return answer.send(refused(NOT_WOKEN));
            }
            let there = book.launches.get(&session).and_then(|launch| launch.there.clone());
            let command = match (command, there) {
                (Command::Send(prompt), Some(there)) => Command::Send(on_this_machine(prompt, there)),
                (Command::Join(prompt), Some(there)) => Command::Join(on_this_machine(prompt, there)),
                (command, _) => command,
            };
            let unsubscribed = match &command {
                Command::Unsubscribe(subscriber) => Some(*subscriber),
                _ => None,
            };
            let keyed = matches!(command, Command::SubscribeAs(_));
            let sent = match (&command, key) {
                (Command::Send(prompt) | Command::Join(prompt), Some(key)) => {
                    Some(waiting::before(book, session, key, prompt))
                }
                (Command::Steer(message), Some(key)) => {
                    let prompt = ide_session::Prompt {
                        message: message.clone(),
                        ..ide_session::Prompt::default()
                    };
                    Some(waiting::before(book, session, key, &prompt))
                }
                _ => None,
            };
            let reply = book.registry.get_mut(session).map(|driver| driver.apply(command));
            let reply = match sent {
                Some(sent) => match waiting::keep(book, session, sent, reply) {
                    Ok(reply) => reply,
                    Err(why) => return answer.refuse(why),
                },
                None => reply,
            };
            let followed = book.followers.entry(client).or_default();
            if let Some(SessionReply::Subscribed {
                subscriber: Some(subscriber),
                ..
            }) = &reply
            {
                followed.insert((session, *subscriber));
                if keyed {
                    calls::take_over(&mut book.followers, client, (session, *subscriber));
                }
            }
            if let Some(subscriber) = unsubscribed
                && let Some(followed) = book.followers.get_mut(&client)
            {
                followed.remove(&(session, subscriber));
            }
            answer.send(Reply::Answer(
                reply.and_then(|reply| serde_json::to_string(&reply).ok()),
            ));
        });
    }

    /// Runs `call` on the session's handle; the answer comes once the agent replied, from whichever thread it does.
    /// A released session tells its agent's id without starting again.
    pub(crate) fn handle(&self, id: u64, call: String, answer: Answer) {
        let bytes = call.len();
        let call: HandleCall = match serde_json::from_str(&call) {
            Ok(call) => call,
            Err(error) => return answer(refused(&format!("not a handle call: {error}"))),
        };
        self.run_handle(id, bytes, call, answer);
    }

    fn run_handle(&self, id: u64, bytes: usize, call: HandleCall, answer: Answer) {
        let session = SessionId::new(id);
        self.answered_of(session, Kind::Request(bytes), answer, move |book, answer| {
            if let (HandleCall::SessionId, Some(parked)) = (&call, book.parked.get(&session)) {
                let reply = HandleReply::Text(parked.session_id());
                return answer.send(Reply::Answer(serde_json::to_string(&reply).ok()));
            }
            if matches!(call, HandleCall::Release) {
                let reply = HandleReply::Flag(watch::release(book, session));
                return answer.send(Reply::Answer(serde_json::to_string(&reply).ok()));
            }
            if !watch::wake(book, session) && book.parked.contains_key(&session) {
                return answer.send(refused(NOT_WOKEN));
            }
            let Some(driver) = book.registry.get(session) else {
                return answer.send(Reply::Answer(None));
            };
            // A session whose agent goes away drops the callback, and `answer` then says the outcome is unknown.
            call.run(
                driver,
                Box::new(move |reply: Option<HandleReply>| {
                    answer.send(Reply::Answer(
                        reply.and_then(|reply| serde_json::to_string(&reply).ok()),
                    ));
                }),
            );
        });
    }

    /// Puts session `id` on `model` and `effort` where its agent offers them, now or once it does; `offered` hears the
    /// agent's first offer.
    pub(crate) fn choose(
        &self,
        id: u64,
        model: Option<String>,
        effort: Option<String>,
        offered: std::sync::mpsc::Sender<()>,
    ) {
        let session = SessionId::new(id);
        let job = Queued::plain(
            Kind::Request(0),
            Box::new(move |book| {
                (book.choices).insert(session, choice::Wanted::new(model, effort, offered));
                choice::settle(book, session);
            }),
        );
        self.post(job.of(session));
    }

    /// Ends the session and lets it go.
    pub(crate) fn end(&self, id: u64, answer: Answer) {
        let session = SessionId::new(id);
        self.answered_of(session, Kind::Control, answer, move |book, answer| {
            end_session(book, session);
            answer.send(Reply::Done);
        });
    }

    /// The sessions the server runs, the released ones included.
    pub(crate) fn list(&self, answer: Answer) {
        self.answered(Kind::Request(0), answer, move |book, answer| {
            let mut ids: Vec<u64> = (book.registry.ids().into_iter())
                .chain(book.parked.keys().copied())
                .map(SessionId::get)
                .collect();
            ids.sort_unstable();
            answer.send(Reply::Sessions(ids));
        });
    }

    /// The threads of the sessions `ids` names, or of all sessions without `ids`, handed over without serializing them;
    /// a parked session gives its last thread and stays asleep.
    pub(crate) fn threads(&self, ids: Option<Vec<u64>>, done: Threads) {
        self.post(Queued::plain(
            Kind::Request(0),
            Box::new(move |book| {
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
            }),
        ));
    }

    /// The folder of session `id` and the checkpoints it took, newest first; `None` for a session the server does not
    /// run.
    pub(crate) fn checkpoints(&self, id: u64, done: Box<dyn FnOnce(Option<Kept>) + Send>) {
        let session = SessionId::new(id);
        let job = Queued::plain(
            Kind::Request(0),
            Box::new(move |book| {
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
            }),
        );
        self.post(job.of(session));
    }

    /// Drops the subscribers of a client that went away, whose sessions keep running.
    pub(crate) fn forget(&self, client: u64) {
        let Some(queue) = self.worker.lock_ignoring_poison().clone() else {
            return;
        };
        let _ = queue.push(Queued::plain(
            Kind::Internal,
            Box::new(move |book| {
                for (session, subscriber) in book.followers.remove(&client).unwrap_or_default() {
                    if let Some(driver) = book.registry.get_mut(session) {
                        driver.apply(Command::Unsubscribe(subscriber));
                    }
                }
            }),
        ));
    }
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
    choice::settle(book, session);
    calls::confirm(book, session);
    waiting::heard(book, session);
    if let Some(hub) = hub.upgrade() {
        if let Some(named) = book.registry.get(session).and_then(|driver| driver.session_id()) {
            hub.tabs().named(session.get(), named);
        }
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
