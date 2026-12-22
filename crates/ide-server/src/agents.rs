//! The agent sessions the server runs (E291): one thread owns the registry, every call becomes a job on it, and a
//! session lives until a client ends it, not while a window follows it.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use ide_agent_host::notify::{Logged, Notifier};
use ide_core::LockIgnoringPoison;
use ide_session::manage::ActCall;
use ide_session::{
    Command, Driver, HandleCall, HandleReply, LaunchError, PortableLaunch, Registry, Reply as SessionReply, SessionId,
    SubscriberId, UserRule,
};
use ide_thread::actor::{self, Actor};
use ide_wire::{Content, Event, Refusal, Reply, SessionEntry, refusal};

use crate::hub::Hub;

mod busy;
mod calls;
mod checkpoints;
mod choice;
mod editor_queries;
mod git;
mod prompt_handover;
mod queue;
mod trust;
mod watch;
mod worker;

pub(crate) use ide_server_agents::{kept_prompts, run_once};

pub(crate) use calls::{key_of, key_of_kind};
pub(crate) use kept_prompts::Place;
pub(crate) use kept_prompts::{count_prints, print, print_of};
pub(crate) use prompt_handover::Note;
pub(crate) use run_once::{Clock, LIFETIME};
pub(crate) use trust::may_run_in;

use queue::{Kind, Pending, Poster, Queue, Queued};

type Job = Box<dyn FnOnce(&mut Book) + Send>;

/// Where the threads of sessions go, each with its session's number.
pub(crate) type Threads = Box<dyn FnOnce(Vec<(u64, ide_thread::Thread)>) + Send>;

/// Who sends a session command: the connection that takes its subscribers, and whom the thread names.
pub(crate) struct Caller {
    pub(crate) client: u64,
    pub(crate) actor: Actor,
    /// Whether it runs on the server's own machine, as the transport proves.
    pub(crate) here: bool,
}

impl Caller {
    /// The server itself, which acts for `actor`.
    pub(crate) fn server(actor: &Actor) -> Caller {
        Caller {
            client: crate::cloud::state::CLIENT,
            actor: actor.clone(),
            here: true,
        }
    }
}

/// The answer carrying `value`.
fn answer_of<T: serde::Serialize>(value: &T) -> Reply {
    Reply::Answer(Content::of(value).ok())
}

/// The refusal of a start that failed, with the agent's own error for a client that tells them apart.
fn not_started(error: &LaunchError) -> Refusal {
    let refusal = Refusal::coded(refusal::NOT_STARTED, error.to_string());
    match serde_json::to_value(error) {
        Ok(why) => refusal.with(ide_wire::stored_reply::WHY, why),
        Err(_) => refusal,
    }
}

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
    /// The sessions in folders the server knows nothing of, which a client on this machine spoke for.
    vouched: HashSet<SessionId>,
    watches: HashMap<SessionId, watch::Watched>,
    parked: HashMap<SessionId, watch::Parked>,
    /// The checkpoints each session took, as its feed told them.
    checkpoints: HashMap<SessionId, Vec<ide_git::Checkpoint>>,
    /// The turns whose end is being recorded in their checkpoint, by their sessions.
    finishing: HashMap<SessionId, HashSet<ide_session::TurnId>>,
    closing: HashMap<SessionId, checkpoints::Closing>,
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
    kept: Arc<Mutex<kept_prompts::Kept>>,
    listed: Listed,
}

/// The list of sessions as the clients know it, which goes on over a failed book.
type Listed = Arc<crate::roster::Roster<SessionEntry>>;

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
    once: Arc<run_once::Once>,
    /// The prompts answered for that wait for their agent (C1).
    kept: Arc<Mutex<kept_prompts::Kept>>,
    listed: Listed,
    /// The thread that starts the tabs whose prompts waited over a restart.
    resuming: Mutex<Option<std::thread::JoinHandle<()>>>,
}

/// Runs `call` on the handle of `driver`'s session, whose reply goes to `answer` as `told` says it.
fn run_on_handle(driver: &mut Driver, call: HandleCall, answer: Pending, told: fn(HandleReply) -> Reply) {
    if calls::needs_agent(&call) {
        driver.rouse();
    }
    // A session whose agent goes away drops the callback, and `answer` then says the outcome is unknown.
    call.run(
        driver,
        Box::new(move |reply: Option<HandleReply>| match reply {
            Some(reply) => answer.send(told(reply)),
            None => answer.refuse(calls::gone()),
        }),
    );
}

/// Ends the session for `by` and lets go of everything the book holds of it.
fn end_session(book: &mut Book, session: SessionId, by: &Caller) {
    if let Some(hub) = book.hub.upgrade() {
        hub.tabs().session_ended(session.get(), &by.actor);
    }
    if let Some(driver) = book.registry.remove(session) {
        checkpoints::close(book, session, driver);
    }
    kept_prompts::lock(&book.kept).ended(session.get(), Some(by.client));
    book.keepers.remove(&session);
    book.launches.remove(&session);
    book.vouched.remove(&session);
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
            listed: Arc::default(),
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
        self.git.assume(env.clone());
        self.post(Queued::plain(
            Kind::Internal,
            Box::new(move |book| book.login = Some(env)),
        ));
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
                        return job.refuse(refusal::NO_WORKER);
                    }
                },
            }
        };
        if let Err((job, code)) = queue.push(job) {
            job.refuse(code);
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
            listed: Arc::clone(&self.listed),
        }
    }

    /// Starts the session `launch` of the server itself describes, whose requests all go to the user, with no more trust
    /// than its folder has; answered with [`Reply::Started`] or a refusal.
    pub(crate) fn start(&self, launch: &Content, answer: Answer) {
        self.start_as(false, launch, answer);
    }

    /// [`Agents::start`] as for a client on this machine, which speaks for a folder the server does not list.
    #[cfg(test)]
    pub(crate) fn start_here(&self, launch: &Content, answer: Answer) {
        self.start_as(true, launch, answer);
    }

    fn start_as(&self, here: bool, launch: &Content, answer: Answer) {
        match launch.read_call::<PortableLaunch>() {
            Ok(portable) => self.run_start_for(here, launch.text().len(), portable, answer),
            Err(why) => answer(Reply::Refused(why)),
        }
    }

    fn run_start_for(&self, here: bool, bytes: usize, mut portable: PortableLaunch, answer: Answer) {
        let Some(hub) = self.hub.upgrade() else {
            return answer(Reply::Refused(Refusal::of(refusal::NO_WORKER)));
        };
        match trust::settle(&hub, &mut portable, here) {
            Ok(()) => {
                let vouched = here && trust::is_unknown(&hub, &portable.folder);
                self.run_start(bytes, (portable, vouched), answer);
            }
            Err(why) => answer(Reply::refused_as(refusal::UNTRUSTED, why)),
        }
    }

    fn run_start(&self, bytes: usize, (portable, vouched): (PortableLaunch, bool), answer: Answer) {
        self.answered(Kind::Request(bytes), answer, move |book, answer| {
            let started = editor_queries::launch(portable.clone(), &book.hub, &mut book.login)
                .and_then(|launch| book.registry.start(launch, Box::new(UserRule)));
            if let Ok(session) = started {
                book.numbered.fetch_max(session.get(), Ordering::Relaxed);
                if let Some(hub) = book.hub.upgrade() {
                    hub.tabs().numbered(session.get());
                }
                let place = prompt_handover::place_of(&portable);
                book.launches.insert(session, portable);
                if vouched {
                    book.vouched.insert(session);
                }
                watch::keep(book, session);
                prompt_handover::requeue(book, session, &place);
            }
            match started {
                Ok(session) => answer.send(Reply::Started { session: session.get() }),
                Err(error) => answer.refuse(not_started(&error)),
            }
        });
    }

    /// Runs `command` on the session for `caller`, remembering the subscribers its client takes.
    pub(crate) fn command(&self, caller: Caller, id: u64, command: &Content, answer: Answer) {
        match command.read_call() {
            Ok(read) => match calls::unreadable(&read) {
                None => self.run_command(caller, id, command.text().len(), (read, None), answer),
                Some(why) => answer(Reply::Refused(why)),
            },
            Err(why) => answer(Reply::Refused(why)),
        }
    }

    /// Runs `command`, a prompt under the call's `key` kept until its agent takes it (C1), on session `id`.
    fn run_command(
        &self,
        caller: Caller,
        id: u64,
        bytes: usize,
        keyed: (Command, Option<prompt_handover::Keyed>),
        answer: Answer,
    ) {
        let Caller { client, actor, .. } = caller;
        let (mut command, key) = keyed;
        command.sent_by(&actor);
        let kind = match command {
            Command::StopTurn | Command::StopTask(_) | Command::Close { .. } => Kind::Control,
            _ => Kind::Request(bytes),
        };
        let session = SessionId::new(id);
        self.answered_of(session, kind, answer, move |book, answer| {
            let asked = (client, session);
            let feeds = calls::FeedCall::of(&command);
            if feeds.is_stale(book, asked) {
                return answer.send(answer_of(&SessionReply::Done));
            }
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
                    return answer.send(answer_of(&reply));
                }
            }
            if let Err(why) = watch::wake(book, session) {
                return answer.refuse(why);
            }
            let there = book.launches.get(&session).and_then(|launch| launch.there.clone());
            let mut command = match (command, there) {
                (Command::Send(prompt), Some(there)) => Command::Send(on_this_machine(prompt, there)),
                (Command::Join(prompt), Some(there)) => Command::Join(on_this_machine(prompt, there)),
                (command, _) => command,
            };
            if let Some(reply) = prompt_handover::came_back(book, asked, &command) {
                return answer.send(answer_of(&reply));
            }
            calls::only_held(book, asked, &mut command);
            let sent = key.map(|key| prompt_handover::before(book, asked, key, &mut command));
            let sent = match sent.transpose() {
                Ok(sent) => sent,
                Err(why) => return answer.refuse(why),
            };
            let reply = match book.registry.get_mut(session) {
                Some(driver) => match command.on_handle(Some(driver.kind())) {
                    Some(call) => return run_on_handle(driver, call, answer, |reply| answer_of(&reply.applied())),
                    None => Some(driver.apply_by(command, &actor)),
                },
                None => None,
            };
            let reply = match sent {
                Some(sent) => match prompt_handover::keep(book, session, &sent, reply) {
                    Ok(reply) => reply,
                    Err(why) => return answer.refuse(why),
                },
                None => reply,
            };
            let Some(reply) = reply else {
                return answer.refuse(calls::gone());
            };
            feeds.answered(book, asked, &reply);
            answer.send(answer_of(&reply));
        });
    }

    /// Runs `call` on the session's handle; the answer comes once the agent replied, from whichever thread it does.
    /// A released session tells its agent's id without starting again.
    pub(crate) fn handle(&self, id: u64, call: &Content, answer: Answer) {
        match call.read_call() {
            Ok(read) => self.run_handle(id, call.text().len(), read, answer),
            Err(why) => answer(Reply::Refused(why)),
        }
    }

    fn run_handle(&self, id: u64, bytes: usize, call: HandleCall, answer: Answer) {
        let session = SessionId::new(id);
        self.answered_of(session, Kind::Request(bytes), answer, move |book, answer| {
            if let (HandleCall::SessionId, Some(parked)) = (&call, book.parked.get(&session)) {
                let reply = HandleReply::Text(parked.session_id());
                return answer.send(answer_of(&reply));
            }
            if let HandleCall::Act(ActCall::Rename { revision, .. }) = &call
                && *revision != book.listed.revision()
            {
                return answer.refuse(Refusal::outdated(book.listed.revision()));
            }
            if matches!(call, HandleCall::Release) {
                let reply = HandleReply::Flag(watch::release(book, session));
                return answer.send(answer_of(&reply));
            }
            if let Err(why) = watch::wake(book, session) {
                return answer.refuse(why);
            }
            let Some(driver) = book.registry.get_mut(session) else {
                return answer.refuse(calls::gone());
            };
            run_on_handle(driver, call, answer, |reply| answer_of(&reply));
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
        self.end_by(Caller::server(&Actor::of(actor::SERVER)), id, answer);
    }

    /// Ends session `id`, whose start nobody waits for any more; its prompts wait for their conversation to run again.
    pub(crate) fn abandon(&self, id: u64, answer: Answer) {
        let session = SessionId::new(id);
        self.answered_of(session, Kind::Control, answer, move |book, answer| {
            prompt_handover::released(book, session);
            kept_prompts::lock(&book.kept).untold(id);
            end_session(book, session, &Caller::server(&Actor::of(actor::SERVER)));
            prompt_handover::settled(book);
            answer.send(Reply::Done);
        });
    }

    /// [`Agents::end`] for `by`.
    pub(crate) fn end_by(&self, by: Caller, id: u64, answer: Answer) {
        let session = SessionId::new(id);
        self.answered_of(session, Kind::Control, answer, move |book, answer| {
            end_session(book, session, &by);
            prompt_handover::settled(book);
            answer.send(Reply::Done);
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
                prompt_handover::gone(book, client);
            }),
        ));
    }
}

fn flush(book: &mut Book, session: SessionId, hub: &Weak<Hub>) {
    checkpoints::closes(book, session);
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
    prompt_handover::heard(book, session);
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
    let map = ide_remote::path_map::PathMap::new(here, there);
    prompt.buffers.retain_mut(|(path, _)| match map.to_there(path) {
        Some(moved) => {
            *path = moved;
            true
        }
        None => false,
    });
    prompt
}
