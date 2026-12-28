//! The agent sessions the server runs (E291): one thread owns the registry, every call becomes a job on it, and a
//! session lives until a client ends it, not while a window follows it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use ide_agent_host::notify::{Logged, Notifier};
use ide_core::LockIgnoringPoison;
use ide_core::explain::Explained;
use ide_session::accounts::{Chosen, Harness};
use ide_session::manage::ActCall;
use ide_session::{
    Command, Driver, HandleCall, HandleReply, LaunchError, PortableLaunch, Prompt, Registry, Reply as SessionReply,
    SessionId, UserRule,
};
use ide_thread::Attachment;
use ide_thread::actor::{self, Actor};
use ide_wire::{Event, Refusal, SessionEntry, SessionList, refusal};

use ide_server_common::clients::Clients;
use ide_server_common::roster::Roster;
use ide_server_tabs::{Tabs, place};

use crate::{kept_prompts, run_once};

mod account;
mod asking;
mod busy;
mod calls;
mod checkpoints;
mod choice;
mod editor_queries;
mod git;
mod prompt_handover;
mod queue;
mod sessions;
mod trust;
mod watch;
mod worker;

pub use asking::{Question, Verdict, Waiting};
pub use busy::Names;
pub use calls::{Told, kept_launch, key_of_kind};
pub use kept_prompts::Place;
pub use kept_prompts::{count_prints, print, print_of};
pub use prompt_handover::Note;
pub use run_once::{Clock, LIFETIME};

use queue::{Kind, Pending, Poster, Queue, Queued};

type Job = Box<dyn FnOnce(&mut Book) + Send>;

/// The client number the server itself has with the agents; real clients count up from 1.
pub const CLIENT: u64 = u64::MAX;

/// What the agents reach of the server around them, which may go before their thread does.
pub trait Host: Send + Sync {
    fn tabs(&self) -> &Tabs;

    fn connected(&self) -> &Clients;

    fn agents(&self) -> &Agents;

    /// Starts what the kept tab `tab` runs for `by`; its session's number, where it runs one.
    fn start_tab(&self, tab: &str, by: &Actor) -> Result<Option<u64>, Explained>;

    /// Prompt `key` of the server itself, of this `print`, goes to `session` now, whose `thread` it finds so.
    fn prompt_goes(&self, key: &str, session: u64, print: &str, thread: &ide_thread::Thread);

    /// `prompt` of call `key` waits on the disk since an earlier run of the server.
    fn prompt_waits(&self, key: &str, prompt: &Prompt);

    /// The server's own tools for the agent of `thread`, which it runs in `folder`; none where agents get none.
    fn tools(&self, thread: &ide_thread::ThreadId, folder: &std::path::Path) -> Option<ide_session::ToolServer> {
        let _ = (thread, folder);
        None
    }

    /// The variable, with its value, that proves the program of the tools was started for `thread`, for an agent whose
    /// process does not tell.
    fn proof(&self, _thread: &str) -> Option<(String, String)> {
        None
    }

    /// The account sessions of `harness` on this machine run with; none for the agent's own login.
    fn account(&self, harness: Harness) -> Option<Chosen> {
        let _ = harness;
        None
    }

    /// Account `id` of `harness` used up its plan until `resets`; the name of the account that takes over, if any.
    fn limit_reached(&self, harness: Harness, id: &str, resets: Option<std::time::SystemTime>) -> Option<String> {
        let _ = (harness, id, resets);
        None
    }
}

/// Where the threads of sessions go, each with its session's number.
pub type Threads = Box<dyn FnOnce(Vec<(u64, ide_thread::Thread)>) + Send>;

/// Who sends a session command: the connection that takes its subscribers, and whom the thread names.
pub struct Caller {
    pub client: u64,
    pub actor: Actor,
    /// Whether it runs on the server's own machine, as the transport proves.
    pub here: bool,
}

impl Caller {
    /// The server itself, which acts for `actor`.
    pub fn server(actor: &Actor) -> Caller {
        Caller {
            client: CLIENT,
            actor: actor.clone(),
            here: true,
        }
    }
}

/// The refusal of a start that failed, with the agent's own error for a client that tells them apart.
fn not_started(error: &LaunchError) -> Refusal {
    let refusal = Refusal::coded(refusal::NOT_STARTED, error.to_string());
    match serde_json::to_value(error) {
        Ok(why) => refusal.with(ide_wire::stored_reply::WHY, why),
        Err(_) => refusal,
    }
}

/// Where an answer goes once the registry's thread has it, or why it did not run.
pub type Answer<T> = Box<dyn FnOnce(Result<T, Refusal>) + Send>;

/// About how many bytes `command` holds of what its message carries, which the queue bounds.
fn weight(command: &Command) -> usize {
    let message = match command {
        Command::Send(prompt) | Command::Join(prompt) => &prompt.message,
        Command::Steer(message) => message,
        _ => return 0,
    };
    let attached = (message.attachments.iter()).map(|attachment| match attachment {
        Attachment::Image { data, .. } => data.len(),
        Attachment::Selection { text, .. } | Attachment::External { text, .. } => text.len(),
        _ => 0,
    });
    message.text.len() + attached.sum::<usize>()
}

/// How the server tells the user that an agent finished or waits while no Mac client is connected.
type SharedNotifier = Arc<Mutex<Arc<dyn Notifier>>>;

/// The checkpoints of one session with the folder they are of.
pub struct Kept {
    pub folder: std::path::PathBuf,
    pub checkpoints: Vec<ide_git::Checkpoint>,
    /// The name its checkpoints are kept under in git, which outlives the server's memory of them.
    pub thread: Option<String>,
}

/// The registry with what the server keeps beside it.
struct Book {
    registry: Registry,
    sessions: sessions::Sessions,
    host: Weak<dyn Host>,
    jobs: Poster,
    notifier: SharedNotifier,
    finishes: Finishes,
    git: &'static git::LoginGit,
    /// Which book of the registry's thread this is, so the timers of a failed one do not reach it.
    generation: u64,
    /// The highest session number any book gave.
    numbered: Arc<AtomicU64>,
    /// The prompts answered for that wait for their agent.
    kept: Arc<Mutex<kept_prompts::Kept>>,
    listed: Listed,
    /// Who waits for an answer to what the server itself asked the user.
    hearers: asking::Hearers,
}

/// The list of sessions as the clients know it, which goes on over a failed book.
type Listed = Arc<Roster<SessionEntry>>;

/// How long a question about the sessions' threads waits by default.
const PATIENCE_MS: u64 = 5_000;

/// How often each session finished, by number, which the iPhone's notices count.
type Finishes = Arc<Mutex<HashMap<u64, u64>>>;

/// The server's sessions, started on the first session call.
pub struct Agents {
    host: Weak<dyn Host>,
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
    /// The calls clients sent under ids of their own.
    once: Arc<run_once::Once>,
    /// The prompts answered for that wait for their agent.
    kept: Arc<Mutex<kept_prompts::Kept>>,
    listed: Listed,
    /// The thread that starts the tabs whose prompts waited over a restart.
    resuming: Mutex<Option<std::thread::JoinHandle<()>>>,
}

/// Runs `call` on the handle of `driver`'s session, whose reply goes to `answer` as `told` says it.
fn run_on_handle<T: Send + 'static>(
    driver: &mut Driver,
    call: HandleCall,
    answer: Pending<T>,
    told: fn(HandleReply) -> T,
) {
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
    if let Some(host) = book.host.upgrade() {
        host.tabs().session_ended(session.get(), &by.actor);
    }
    match book.registry.remove(session) {
        Some(driver) => checkpoints::close(book, session, driver),
        None if book.sessions.contains(session) => drop(book.sessions.remove(session)),
        None => {}
    }
    kept_prompts::lock(&book.kept).ended(session.get(), Some(by.client));
}

impl Agents {
    pub fn new(host: Weak<dyn Host>) -> Agents {
        Agents {
            host,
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
    pub fn flush_once(&self) {
        self.once.flush();
    }

    /// The calls clients sent under ids of their own.
    #[cfg(any(test, feature = "testing"))]
    pub fn sent_once(&self) -> &run_once::Once {
        &self.once
    }

    /// Keeps the calls clients sent under ids of their own in `file` from now on, `now` in milliseconds since 1970.
    pub fn keep_once_in(&self, file: std::path::PathBuf, now: f64) {
        self.once.keep_in(file, now);
    }

    /// The server the sessions belong to, for work that outlives the call that started it.
    pub fn host(&self) -> Weak<dyn Host> {
        Weak::clone(&self.host)
    }

    /// How long a question about the sessions' threads waits for the registry's thread before it counts as unanswered.
    pub fn patience(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.patience.load(Ordering::Relaxed))
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn set_patience(&self, patience: std::time::Duration) {
        let millis = u64::try_from(patience.as_millis()).unwrap_or(u64::MAX);
        self.patience.store(millis, Ordering::Relaxed);
    }

    /// Holds the registry's thread in a job until the returned sender is dropped.
    #[cfg(any(test, feature = "testing"))]
    pub fn hold(&self) -> std::sync::mpsc::Sender<()> {
        let (release, gate) = std::sync::mpsc::channel::<()>();
        let (started, running) = std::sync::mpsc::channel();
        self.post(Queued::plain(
            Kind::Internal,
            Box::new(move |_| {
                let _ = started.send(());
                let _ = gate.recv();
            }),
        ));
        let runs = running.recv_timeout(std::time::Duration::from_secs(10)).is_ok();
        assert!(runs, "the registry's thread runs");
        release
    }

    /// The git the checkpoints of the server's sessions are read and restored with.
    pub fn git(&self) -> &'static dyn ide_agent_host::checkpoints::GitSource {
        self.git
    }

    /// The login shell's environment, as the server's git and the CI's `gh` and `glab` take it.
    pub fn login_environment(&self) -> ide_process::login_env::Variables {
        self.git.environment()
    }

    /// Takes `env` as the login shell's environment from now on, for tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn assume_login_environment(&self, env: Vec<(String, String)>) {
        self.git.assume(env);
    }

    /// How often session `id` finished since the server started it.
    pub fn finished(&self, id: u64) -> u64 {
        self.finishes.lock_ignoring_poison().get(&id).copied().unwrap_or(0)
    }

    /// Posts `notice` as the server's sessions post theirs.
    pub fn post_notice(&self, notice: &ide_agent_host::notify::Notice) {
        let notifier = Arc::clone(&self.notifier.lock_ignoring_poison());
        notifier.post(notice);
    }

    /// Posts the notices of the server's sessions through `notifier` from now on; the log takes them until then.
    pub fn set_notifier(&self, notifier: Arc<dyn Notifier>) {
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

    fn answered<T: 'static>(
        &self,
        kind: Kind,
        answer: Answer<T>,
        job: impl FnOnce(&mut Book, Pending<T>) + Send + 'static,
    ) {
        self.post(Queued::answered(kind, Pending::new(answer), job));
    }

    /// [`Agents::answered`] for a job that works on `session` alone.
    fn answered_of<T: 'static>(
        &self,
        session: SessionId,
        kind: Kind,
        answer: Answer<T>,
        job: impl FnOnce(&mut Book, Pending<T>) + Send + 'static,
    ) {
        self.post(Queued::answered(kind, Pending::new(answer), job).of(session));
    }

    fn setup(&self) -> worker::Setup {
        worker::Setup {
            git: self.git,
            host: Weak::clone(&self.host),
            notifier: Arc::clone(&self.notifier),
            finishes: Arc::clone(&self.finishes),
            numbered: Arc::clone(&self.numbered),
            kept: Arc::clone(&self.kept),
            listed: Arc::clone(&self.listed),
        }
    }

    /// Starts the session `launch` of the server itself describes, whose requests all go to the user, with no more trust
    /// than its folder has; answered with the session's number.
    pub fn start(&self, launch: PortableLaunch, answer: Answer<u64>) {
        self.run_start_for(false, 0, launch, answer);
    }

    /// [`Agents::start`] as for a client on this machine, which speaks for a folder the server does not list.
    #[cfg(any(test, feature = "testing"))]
    pub fn start_here(&self, launch: PortableLaunch, answer: Answer<u64>) {
        self.run_start_for(true, 0, launch, answer);
    }

    fn run_start_for(&self, here: bool, bytes: usize, mut portable: PortableLaunch, answer: Answer<u64>) {
        let Some(host) = self.host.upgrade() else {
            return answer(Err(Refusal::of(refusal::NO_WORKER)));
        };
        match place::settle(host.tabs(), &mut portable, here) {
            Ok(()) => {
                let vouched = here && place::is_unknown(host.tabs(), &portable.folder);
                self.run_start(bytes, (portable, vouched), answer);
            }
            Err(why) => answer(Err(Refusal::coded(refusal::UNTRUSTED, why))),
        }
    }

    fn run_start(&self, bytes: usize, (portable, vouched): (PortableLaunch, bool), answer: Answer<u64>) {
        self.answered(Kind::Request(bytes), answer, move |book, answer| {
            let started =
                editor_queries::launch(portable.clone(), &book.host, book.git).and_then(|(launch, account)| {
                    let session = book.registry.start(launch, Box::new(UserRule))?;
                    Ok((session, account))
                });
            let started = started.map(|(session, account)| {
                book.numbered.fetch_max(session.get(), Ordering::Relaxed);
                if let Some(host) = book.host.upgrade() {
                    host.tabs().numbered(session.get());
                }
                let held = prompt_handover::place_of(&portable);
                book.sessions.started(session, portable, vouched);
                if let Some(record) = book.sessions.get_mut(session) {
                    record.account = account;
                }
                watch::keep(book, session);
                prompt_handover::requeue(book, session, &held);
                session
            });
            match started {
                Ok(session) => answer.send(session.get()),
                Err(error) => answer.refuse(not_started(&error)),
            }
        });
    }

    /// Runs `command` on the session for `caller`, remembering the subscribers its client takes.
    pub fn command(&self, caller: Caller, id: u64, command: Command, answer: Answer<SessionReply>) {
        let bytes = weight(&command);
        self.run_command(caller, id, bytes, (command, None), answer);
    }

    /// Runs `command`, a prompt under the call's `key` kept until its agent takes it, on session `id`.
    fn run_command(
        &self,
        caller: Caller,
        id: u64,
        bytes: usize,
        keyed: (Command, Option<prompt_handover::Keyed>),
        answer: Answer<SessionReply>,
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
                return answer.send(SessionReply::Done);
            }
            // Reading the thread, as the iPhone bridge does every round, leaves a released session asleep.
            if let Some(reply) = book.sessions.get(session).and_then(|record| asleep(record, &command)) {
                return answer.send(reply);
            }
            if let Err(why) = watch::wake(book, session) {
                return answer.refuse(why);
            }
            let there = (book.sessions.get(session)).and_then(|record| record.launch.there.clone());
            let mut command = match (command, there) {
                (Command::Send(prompt), Some(there)) => Command::Send(on_this_machine(prompt, there)),
                (Command::Join(prompt), Some(there)) => Command::Join(on_this_machine(prompt, there)),
                (command, _) => command,
            };
            if let Some(reply) = prompt_handover::came_back(book, asked, &command) {
                return answer.send(reply);
            }
            let own = (book.registry.get_mut(session))
                .and_then(|driver| asking::answered((session, driver), &mut book.hearers, &command, &actor));
            if let Some(reply) = own {
                flush(book, session);
                return answer.send(reply);
            }
            if matches!(command, Command::StopTurn)
                && let Some(driver) = book.registry.get_mut(session)
            {
                asking::stopped((session, driver), &mut book.hearers);
            }
            calls::only_held(book, asked, &mut command);
            let sent = key.map(|key| prompt_handover::before(book, asked, key, &mut command));
            let sent = match sent.transpose() {
                Ok(sent) => sent,
                Err(why) => return answer.refuse(why),
            };
            let reply = match book.registry.get_mut(session) {
                Some(driver) => match command.on_handle(Some(driver.kind())) {
                    Some(call) => return run_on_handle(driver, call, answer, HandleReply::applied),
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
            answer.send(reply);
        });
    }

    /// Runs `call` on the session's handle; the answer comes once the agent replied, from whichever thread it does.
    /// A released session tells its agent's id without starting again.
    pub fn handle(&self, id: u64, call: HandleCall, answer: Answer<HandleReply>) {
        self.run_handle(id, 0, call, answer);
    }

    fn run_handle(&self, id: u64, bytes: usize, call: HandleCall, answer: Answer<HandleReply>) {
        let session = SessionId::new(id);
        self.answered_of(session, Kind::Request(bytes), answer, move |book, answer| {
            if let (HandleCall::SessionId, Some(parked)) = (&call, book.sessions.parked(session)) {
                return answer.send(HandleReply::Text(parked.launch.resume.clone()));
            }
            if let HandleCall::Act(ActCall::Rename { revision, .. }) = &call
                && *revision != book.listed.revision()
            {
                return answer.refuse(Refusal::outdated(book.listed.revision()));
            }
            if matches!(call, HandleCall::Release) {
                return answer.send(HandleReply::Flag(watch::release(book, session)));
            }
            if let Err(why) = watch::wake(book, session) {
                return answer.refuse(why);
            }
            let Some(driver) = book.registry.get_mut(session) else {
                return answer.refuse(calls::gone());
            };
            run_on_handle(driver, call, answer, |reply| reply);
        });
    }

    /// Puts session `id` on `model` and `effort` where its agent offers them, now or once it does; `offered` hears the
    /// agent's first offer.
    pub fn choose(&self, id: u64, model: Option<String>, effort: Option<String>, offered: std::sync::mpsc::Sender<()>) {
        let session = SessionId::new(id);
        let job = Queued::plain(
            Kind::Request(0),
            Box::new(move |book| {
                if let Some(record) = book.sessions.get_mut(session) {
                    record.wanted = Some(choice::Wanted::new(model, effort, offered));
                }
                choice::settle(book, session);
            }),
        );
        self.post(job.of(session));
    }

    /// Ends the session for the server itself.
    #[cfg(any(test, feature = "testing"))]
    pub fn end(&self, id: u64, answer: Answer<()>) {
        self.end_by(Caller::server(&Actor::of(actor::SERVER)), id, answer);
    }

    /// Ends session `id`, whose start nobody waits for any more; its prompts wait for their conversation to run again.
    pub fn abandon(&self, id: u64, answer: Answer<()>) {
        let session = SessionId::new(id);
        self.answered_of(session, Kind::Control, answer, move |book, answer| {
            prompt_handover::released(book, session);
            kept_prompts::lock(&book.kept).untold(id);
            end_session(book, session, &Caller::server(&Actor::of(actor::SERVER)));
            prompt_handover::settled(book);
            answer.send(());
        });
    }

    /// Ends the session for `by` and lets it go.
    pub fn end_by(&self, by: Caller, id: u64, answer: Answer<()>) {
        let session = SessionId::new(id);
        self.answered_of(session, Kind::Control, answer, move |book, answer| {
            end_session(book, session, &by);
            prompt_handover::settled(book);
            answer.send(());
        });
    }

    /// Every session the server runs, the released ones included, with its agent's id.
    pub fn session_list(&self, answer: Answer<SessionList>) {
        self.answered(Kind::Request(0), answer, move |book, answer| {
            let (revision, sessions, news) = book.listed.ask(|| calls::entries(book));
            answer.send(SessionList { revision, sessions });
            calls::tell(book, news);
        });
    }

    /// The threads of the sessions `ids` names, or of all sessions without `ids`, handed over without serializing them;
    /// a parked session gives its last thread and stays asleep.
    pub fn threads(&self, ids: Option<Vec<u64>>, done: Threads) {
        self.post(Queued::plain(
            Kind::Request(0),
            Box::new(move |book| {
                let ids = ids.unwrap_or_else(|| {
                    let mut all: Vec<u64> = (book.registry.ids().into_iter())
                        .chain(book.sessions.all_parked().map(|(session, _)| session))
                        .map(SessionId::get)
                        .collect();
                    all.sort_unstable();
                    all
                });
                let threads = (ids.into_iter())
                    .filter_map(|id| {
                        let session = SessionId::new(id);
                        let thread = match book.sessions.parked(session) {
                            Some(parked) => parked.launch.thread.clone(),
                            None => book.registry.get(session).map(|driver| driver.thread().clone()),
                        };
                        thread.map(|thread| (id, thread))
                    })
                    .collect();
                done(threads);
            }),
        ));
    }

    /// Whether session `id` runs in its agent's sandbox.
    pub fn sandboxed(&self, id: u64, done: Box<dyn FnOnce(bool) + Send>) {
        let session = SessionId::new(id);
        let job = Queued::plain(
            Kind::Request(0),
            Box::new(move |book| {
                done((book.sessions.get(session)).is_some_and(|record| record.launch.choices.sandbox));
            }),
        );
        self.post(job.of(session));
    }

    /// The folder of session `id` and the checkpoints it took, newest first; `None` for a session the server does not
    /// run.
    pub fn checkpoints(&self, id: u64, done: Box<dyn FnOnce(Option<Kept>) + Send>) {
        let session = SessionId::new(id);
        let job = Queued::plain(
            Kind::Request(0),
            Box::new(move |book| {
                let thread = book
                    .registry
                    .get(session)
                    .map(|driver| driver.thread().id().to_string());
                let kept = book.sessions.get(session).map(|record| Kept {
                    folder: record.launch.folder.clone(),
                    checkpoints: checkpoints::newest_first(&record.checkpoints),
                    thread,
                });
                done(kept);
            }),
        );
        self.post(job.of(session));
    }

    /// Drops the subscribers of a client that went away, whose sessions keep running.
    pub fn forget(&self, client: u64) {
        let Some(queue) = self.worker.lock_ignoring_poison().clone() else {
            return;
        };
        let _ = queue.push(Queued::plain(
            Kind::Internal,
            Box::new(move |book| {
                for (session, subscriber) in book.sessions.leave(client) {
                    if let Some(driver) = book.registry.get_mut(session) {
                        driver.apply(Command::Unsubscribe(subscriber));
                    }
                }
                prompt_handover::gone(book, client);
            }),
        ));
    }
}

/// What a released session answers `command` with from what it had, as reading it must not start it again.
fn asleep(record: &sessions::Session, command: &Command) -> Option<SessionReply> {
    let parked = record.parked()?;
    match command {
        Command::Thread => {
            let thread = record.launch.thread.clone()?;
            Some(SessionReply::Thread(Box::new(thread)))
        }
        Command::Offer => Some(SessionReply::Offer(parked.offer.clone())),
        Command::Settings => Some(SessionReply::Settings(parked.settings.clone())),
        _ => None,
    }
}

fn flush(book: &mut Book, session: SessionId) {
    checkpoints::closes(book, session);
    book.registry.flush(session);
    let keeper = (book.sessions.get(session))
        .and_then(sessions::Session::running)
        .and_then(|running| running.keeper);
    let taken = keeper.and_then(|keeper| book.registry.get_mut(session)?.take(keeper));
    if let Some(batch) = taken {
        checkpoints::heard(book, session, &batch.signals);
        account::heard(book, session, &batch.signals);
    }
    watch::observe(book, session);
    choice::settle(book, session);
    calls::confirm(book, session);
    prompt_handover::heard(book, session);
    if let Some(host) = book.host.upgrade() {
        if let Some(named) = book.registry.get(session).and_then(|driver| driver.session_id()) {
            host.tabs().named(session.get(), named);
        }
        (host.connected()).broadcast(&Event::SessionFed { id: session.get() });
    }
}

/// `prompt` of a remote workspace's client with the unsaved buffers it names as this machine names their files;
/// one outside the workspace's folder stays behind.
fn on_this_machine(mut prompt: Prompt, (here, there): (std::path::PathBuf, std::path::PathBuf)) -> Prompt {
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
