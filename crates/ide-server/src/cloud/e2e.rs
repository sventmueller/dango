//! The iPhone's delivery and reading end to end against the real server (E423): the shared outbox, deliverer and
//! matching of `ide_companion` drive prompts through the server's direct way and its iCloud bridge over a fake iCloud,
//! with a network the test cuts and whose replies it loses, a virtual clock for the iPhone's waits, a `claude` stand-in
//! whose thread records what reached it, and restarts of the app and the server. [`World::verdict`] holds every prompt
//! to one execution and a visible outcome.

mod first_prompt;
mod history;
mod phone;
mod restarts;
mod shared_icloud;
mod tabbed;
mod tabs;
mod tests;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use ide_companion::deliver::{Delivery, Failure};
use ide_companion::prompts::{Retry, Sending, retry};
use ide_companion::wire::PhoneCall;
use ide_companion::{
    Action, Answered, COMMAND_FIELD, COMMAND_TYPE, Command, Device, HERE_PREFIX, RECEIPT_FIELD, Receipt, Role,
    SEEN_FIELD, Snapshot, THREAD_FIELD, Taken, ThreadRead, from_json, receipt_record, thread_record, to_json,
};
use ide_core::testing::{Deterministic, Scratch};
use ide_server_agents::testing::{claude_stand_in, start_launch};
use ide_server_cloud::testing::identity;
use ide_session::{Command as SessionCommand, Delivery as TurnDelivery, Reply as SessionReply, TurnId};
use phone::{Phone, Submission};
use shared_icloud::Sky;

use super::bridge::Bridge;
use super::companion::Wake;
use crate::hub::Hub;

/// How long the iPhone looks for a receipt in iCloud before it counts the command as lost, as the app does.
const PATIENCE_MS: f64 = 30_000.0;

/// One run of the server: its hub with the state file the next run reads, and its iCloud bridge.
struct Server {
    hub: Arc<Hub>,
    bridge: Bridge<Sky>,
    _wakes: Receiver<Wake>,
}

impl Server {
    /// A server over the files in `dir` that trusts the folders `trusted` and starts its new threads with `launch`;
    /// the tabs whose prompts waited over a restart started before this returns.
    fn start(dir: &Path, sky: &Sky, trusted: &[PathBuf], launch: &ide_session::PortableLaunch) -> Server {
        let hub = Hub::new("9.9.9", |_| {});
        hub.set_companion_identity(identity(Device::Mac));
        hub.work().use_stand_in(launch.clone());
        let config = launch.folder.with_file_name("claude-config");
        hub.agents().assume_login_environment(history::login(&config));
        hub.tabs().use_trust(tabbed::trust(trusted));
        hub.keep_tabs(dir.join("server-state.json"));
        hub.agents().resumed();
        let (answers, wakes) = mpsc::channel();
        let bridge = Bridge::new(sky.clone(), identity(Device::Mac), answers);
        Server {
            hub,
            bridge,
            _wakes: wakes,
        }
    }

    fn call(&self, call: &PhoneCall) -> Option<String> {
        let phone = ide_thread::actor::Actor::of(ide_thread::actor::PHONE);
        let answer = super::direct::phone(&self.hub, call.clone(), phone);
        answer.ok().map(|answer| answer.text().to_owned())
    }

    /// Command `command` the direct way, answered at once.
    fn direct(&self, command: &Command) -> Answered {
        let json = self.call(&PhoneCall::Command(command.clone()));
        json.and_then(|json| from_json(&json))
            .expect("the direct way answers a command")
    }

    fn snapshot(&self) -> Snapshot {
        let json = self.call(&PhoneCall::Snapshot).expect("a snapshot");
        Snapshot::from_json(&json).expect("a snapshot")
    }

    /// What reached the agents of this run: how often each text went out to one, by the user lines of their threads,
    /// with the images of those lines, and how many prompts their sessions took; those still waiting for the turn
    /// before them count only while the server runs on, as a stop takes them back to its disk.
    fn executed(&self, ended: bool) -> Executed {
        let mut executed = Executed::default();
        let ids = identity(Device::Mac).ids();
        for agent in crate::sessions::agents(self.hub.agents()) {
            let view = crate::cloud::threads::thread_view(&self.hub, &ids, &agent);
            for line in view.lines.iter().filter(|line| line.role == Role::User) {
                *executed.sent.entry(line.text.trim().to_owned()).or_insert(0) += 1;
            }
            tabbed::images_of(&self.hub, agent.id, &mut executed.images);
            let turns = (1..).map_while(|turn| self.delivery(agent.id, turn));
            executed.taken += turns
                .filter(|delivery| {
                    matches!(delivery, TurnDelivery::Sent(_)) || !ended && *delivery == TurnDelivery::Waiting
                })
                .count();
        }
        executed
    }

    /// What became of the prompt agent session `id` took as its turn `turn`; `None` for one it did not take.
    fn delivery(&self, id: u64, turn: u64) -> Option<TurnDelivery> {
        let turn: TurnId = serde_json::from_str(&turn.to_string()).expect("a turn");
        match crate::sessions::command(self.hub.agents(), id, SessionCommand::Delivery(turn)) {
            Some(SessionReply::Delivery(TurnDelivery::Unknown)) | None => None,
            Some(SessionReply::Delivery(delivery)) => Some(delivery),
            Some(_) => None,
        }
    }
}

/// What reached the agents.
#[derive(Debug, Default)]
struct Executed {
    /// How often each text went out to an agent.
    sent: HashMap<String, usize>,
    /// How many prompts the sessions took.
    taken: usize,
    /// The images of the user messages with each text, in the order they went out.
    images: HashMap<String, Vec<Vec<u8>>>,
}

impl Executed {
    fn add(&mut self, other: Executed) {
        for (text, count) in other.sent {
            *self.sent.entry(text).or_insert(0) += count;
        }
        self.taken += other.taken;
        for (text, images) in other.images {
            self.images.entry(text).or_default().extend(images);
        }
    }
}

/// The network between the iPhone and the server.
#[derive(Debug, Default)]
struct Net {
    direct: bool,
    /// How many replies of the direct way get lost after the server carried the command out.
    lose: u32,
}

struct World {
    cx: Deterministic,
    start: Instant,
    /// The iPhone's time when the test began, in milliseconds since 1970; the server keeps the system's clock, which
    /// stays within a command's lifetime of the iPhone's as the tests move time on by minutes at most.
    base: f64,
    dir: Scratch,
    sky: Sky,
    server: Option<Server>,
    phone: Phone,
    net: Net,
    count: u64,
    submissions: Vec<Submission>,
    /// What reached the agents in the server's runs that ended.
    executed: Executed,
    /// Which run of the server this is; each crash copies the files of the last into a folder of its own.
    run: u32,
    trusted: Vec<PathBuf>,
    /// The `claude` stand-in the server's tabs and new threads start.
    launch: ide_session::PortableLaunch,
    /// Hears each prompt the stand-in read, once the world has tabs of it.
    reads: Option<history::Reads>,
}

impl World {
    /// A server with one agent thread `thread` and the iPhone's screen of it, the direct way up.
    fn new(name: &str, thread: &str) -> World {
        let mut world = World::bare(name);
        let session = world.start_agent(thread);
        world.phone.rebind(&session);
        world
    }

    /// A server without agent sessions, the direct way up and the iPhone's screen of no thread open.
    fn bare(name: &str) -> World {
        let dir = Scratch::new(name);
        let sky = Sky::default();
        sky.copy_assets_in(dir.path().join("sky"));
        let launch = tabbed::stand_in(&dir.path().join("agent"));
        let first = dir.path().join("run-0");
        let server = Server::start(&first, &sky, &[], &launch);
        let cx = Deterministic::new(0);
        let start = cx.clock().now();
        let base = ide_core::clock::now_ms_f64();
        let phone = Phone::launch(dir.path().join("outbox.json"), "", base, Vec::new());
        World {
            cx,
            start,
            base,
            dir,
            sky,
            server: Some(server),
            phone,
            net: Net { direct: true, lose: 0 },
            count: 0,
            submissions: Vec::new(),
            executed: Executed::default(),
            run: 0,
            trusted: Vec::new(),
            launch,
            reads: None,
        }
    }

    /// The folder of the files the server of this run keeps.
    fn server_dir(&self) -> PathBuf {
        self.dir.path().join(format!("run-{}", self.run))
    }

    /// The iPhone's time, in milliseconds since 1970.
    fn now(&self) -> f64 {
        self.base + self.cx.clock().now().duration_since(self.start).as_secs_f64() * 1000.0
    }

    fn server(&self) -> &Server {
        self.server.as_ref().expect("the server runs")
    }

    /// Starts a `claude` session with thread `thread` on the server; the id the iPhone shows it by.
    fn start_agent(&mut self, thread: &str) -> String {
        let mut launch = claude_stand_in(self.dir.path());
        launch.thread = Some(ide_thread::Thread::new(
            ide_thread::ThreadId::from(thread),
            "claude",
            self.dir.path(),
        ));
        start_launch(self.server().hub.agents(), &launch);
        let shown = self.server().snapshot();
        (shown.sessions.into_iter())
            .find(|session| session.thread.as_deref() == Some(thread))
            .map(|session| session.id)
            .expect("the session is listed with its thread")
    }

    fn snapshot(&self) -> Snapshot {
        self.server().snapshot()
    }

    /// The user sends `text` on the open screen, which read the thread just before where the server answers.
    fn send(&mut self, text: &str) -> String {
        self.send_with(text, 0)
    }

    /// [`Self::send`] with `images` photos attached, each of its own bytes.
    fn send_with(&mut self, text: &str, images: usize) -> String {
        if self.server.is_some() && self.net.direct {
            self.read_direct();
        }
        self.count += 1;
        let id = format!("p-{}", self.count);
        let now = self.now();
        let images = tabbed::photos(self.dir.path(), &id, images);
        let submission = self.phone.submit(&id, text, images, now);
        self.submissions.push(submission);
        self.pump();
        id
    }

    /// Sends the prompts the deliverer picks now.
    fn pump(&mut self) {
        let queues = self.phone.outbox.queues(self.now());
        for entry in self.phone.deliverer.pick(queues) {
            let id = entry.command.id.clone();
            self.phone.prompts.hear(&id, &Delivery::Sending);
            self.deliver(&entry.command);
        }
    }

    /// `command` directly where the server answers, else, or once its reply got lost, through iCloud under the same
    /// id, as the app sends it.
    fn deliver(&mut self, command: &Command) {
        let assets = (self.phone.outbox.get(&command.id)).map_or_else(Vec::new, ide_companion::outbox::Entry::assets);
        if let (true, Some(server)) = (self.net.direct, &self.server) {
            let answered = server.direct(&tabbed::carried(command, &assets));
            if self.net.lose == 0 {
                let answer = Failure::of(answered.outcome, answered.unclear).map_or(Ok(()), Err);
                return self.answer(&command.id, answer);
            }
            self.net.lose -= 1;
        }
        let mut fields = vec![(COMMAND_FIELD.to_owned(), shared_icloud::sealed(to_json(command)))];
        fields.extend((assets.into_iter()).map(|(field, path)| (field, ide_cloud::Value::Asset(path))));
        if self.sky.put(COMMAND_TYPE, &command.record(), fields) {
            let give_up = self.now() + PATIENCE_MS;
            self.phone.waits.push((command.id.clone(), give_up));
        } else {
            self.answer(&command.id, Err(Failure::Lost("iCloud is offline".into())));
        }
    }

    /// Takes in `answer` to prompt `id` and sends what waits behind it, as the app's deliverer does.
    fn answer(&mut self, id: &str, answer: Result<(), Failure>) {
        if let Some(rest) = self.phone.answered(id, answer) {
            let tell = self.phone.rested.0.clone();
            self.cx.after(rest.wait, move || {
                let _ = tell.send(rest.timer);
            });
        }
        self.pump();
    }

    /// The iPhone looks for the receipts it waits for, and gives up on those past their patience.
    fn poll(&mut self) {
        let now = self.now();
        for (id, give_up) in std::mem::take(&mut self.phone.waits) {
            let receipt =
                (self.sky.text(&receipt_record(&id), RECEIPT_FIELD)).and_then(|json| from_json::<Receipt>(&json));
            match receipt {
                Some(receipt) => self.answer(&id, Failure::of(receipt.outcome, receipt.unclear).map_or(Ok(()), Err)),
                None if now >= give_up => self.answer(&id, Err(Failure::Lost("no receipt".into()))),
                None => self.phone.waits.push((id, give_up)),
            }
        }
    }

    /// Moves time on by `by`: the iPhone's timers fire, the bridge runs a round, the iPhone reads its receipts and
    /// sends what is due.
    fn step(&mut self, by: Duration) {
        self.cx.advance(by);
        self.cx.queue().run_until_idle();
        let ended: Vec<u64> = self.phone.rested.1.try_iter().collect();
        for timer in ended {
            self.phone.deliverer.rested(timer);
        }
        if let Some(server) = &mut self.server {
            server.bridge.round(&server.hub);
        }
        self.poll();
        self.pump();
    }

    /// [`Self::step`]s of two seconds, the bridge's cadence while the iPhone is in front, for `total`.
    fn run_for(&mut self, total: Duration) {
        let step = Duration::from_secs(2);
        let mut passed = Duration::ZERO;
        while passed < total {
            self.step(step);
            passed += step;
        }
    }

    /// The app comes to the front or the network comes back: whatever rests goes now.
    fn kick(&mut self) {
        self.phone.deliverer.kick();
        self.pump();
    }

    /// The thread the direct way, as the screen reads it.
    fn read_direct(&mut self) -> Option<Taken> {
        let tag = self.phone.begin_read();
        let session = self.phone.session.clone();
        let json = self.server().call(&PhoneCall::Thread { session })?;
        self.take(&tag, json)
    }

    /// Says in the presence record that the iPhone is in front and shows its thread, as the app does.
    fn watch(&mut self) {
        let now = ide_core::clock::now_ms_f64();
        let watch = Command {
            id: format!("watch-{now}"),
            sent: now,
            action: Action::Watch {
                sessions: vec![self.phone.session.clone()],
            },
            spoken: false,
        };
        let fields = vec![
            (COMMAND_FIELD.to_owned(), shared_icloud::sealed(to_json(&vec![watch]))),
            (SEEN_FIELD.to_owned(), ide_cloud::Value::Number(now)),
        ];
        self.sky.put(COMMAND_TYPE, &format!("{HERE_PREFIX}phone"), fields);
    }

    /// The thread as iCloud holds it.
    fn read_icloud(&mut self) -> Option<Taken> {
        let tag = self.phone.begin_read();
        let json = self.sky.text(&thread_record(&self.phone.session), THREAD_FIELD)?;
        self.take(&tag, json)
    }

    /// Takes in thread record `json` as a read begun with `tag`.
    fn take(&mut self, tag: &ide_companion::reading::Tag, json: String) -> Option<Taken> {
        let read = ThreadRead {
            tail: None,
            thread: Some(json),
            whole: true,
        };
        let now = self.now();
        self.phone.take_read(tag, &read, now)
    }

    /// The user taps prompt `id`'s row, which did not get through, as the screen handles it: under its id again, as not
    /// sent, or as a new command that takes the submission's place.
    fn retry(&mut self, id: &str) -> Retry {
        let sent = self.phone.prompts.sent(id).expect("the prompt shows");
        let decided = retry(&sent, self.phone.outbox.get(id), true, self.now());
        match &decided {
            Retry::Wait => {}
            Retry::Again => {
                self.phone.prompts.resending(id);
                self.phone.outbox.again(id);
                self.phone.persist();
                self.phone.deliverer.again(id);
                self.pump();
            }
            Retry::Unsent(why) => self.phone.prompts.failed(id, Sending::Unsent(*why)),
            Retry::New => {
                self.send_anew(id);
            }
        }
        decided
    }

    /// The user sends prompt `id` anew as a new command, which takes the submission's place; the id of the new one.
    fn send_anew(&mut self, id: &str) -> String {
        let sent = self.phone.prompts.sent(id).expect("the prompt shows");
        self.phone.prompts.forget(id);
        self.phone.outbox.remove(&[id.to_owned()]);
        self.phone.persist();
        self.submissions.retain(|submission| submission.id != id);
        self.send(&sent.text)
    }

    /// One round of the bridge, without the iPhone looking at what it wrote.
    fn round(&mut self) {
        if let Some(server) = &mut self.server {
            server.bridge.round(&server.hub);
        }
    }

    /// The app is killed and launched again: only the outbox's file carries over, and it comes to the front.
    fn relaunch(&mut self) {
        let heard = std::mem::take(&mut self.phone.heard);
        let (file, session) = (self.dir.path().join("outbox.json"), self.phone.session.clone());
        self.phone = Phone::launch(file, &session, self.now(), heard);
        self.kick();
    }

    /// The server stops, as killed; what reached its agents is counted first.
    fn stop_server(&mut self) {
        if let Some(server) = self.server.take() {
            self.executed.add(server.executed(true));
        }
    }

    /// The server starts again over the files of the last run, its agent sessions gone.
    fn start_server(&mut self) {
        let dir = self.server_dir();
        self.server = Some(Server::start(&dir, &self.sky, &self.trusted, &self.launch));
    }

    /// The server took command `id` and is killed before it ended, as a crash in the middle of carrying it out.
    fn crash_while_running(&mut self, id: &str) {
        let entry = self.phone.outbox.get(id).expect("the prompt waits").clone();
        let now = ide_core::clock::now_ms_f64();
        let once = self.server().hub.companion().once();
        assert_eq!(
            once.begin(id, (entry.command.sent, now), crate::cloud::run_once::Sort::Lasting),
            super::run_once::Begun::New
        );
        self.server = None;
    }

    /// The server ran command `id`, which waits on the iPhone, as having come the other way while the iPhone heard
    /// nothing.
    fn server_runs(&mut self, id: &str) {
        let command = self.phone.outbox.get(id).expect("the prompt waits").command.clone();
        assert_eq!(self.server().direct(&command).outcome, ide_companion::Outcome::Done);
        self.line_names(id);
    }

    /// Waits until the agent took the prompt of command `id` and its line names the command: the line comes with the
    /// agent's word that it took the prompt, which the answer does not wait for.
    fn line_names(&self, id: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.server().hub.agents().holds_prompt(id) || !self.shows_line_of(id) {
            assert!(
                Instant::now() < deadline,
                "the agent never took {id}, or its line does not name it"
            );
        }
    }

    fn shows_line_of(&self, id: &str) -> bool {
        let session = self.phone.session.clone();
        let view = self.server().call(&PhoneCall::Thread { session });
        let view: Option<ide_companion::ThreadView> = view.and_then(|json| from_json(&json));
        view.is_some_and(|view| view.lines.iter().any(|line| line.command.as_deref() == Some(id)))
    }

    /// The server's outcome of command `id` stayed unclear, as when the agent's answer did not come in time; whether
    /// the session took the prompt before is up to the test. One the server did not run yet is noted as going first,
    /// as every prompt is before it goes.
    fn unclear(&mut self, id: &str) {
        let command = self.phone.outbox.get(id).expect("the prompt waits").command.clone();
        let hub = &self.server().hub;
        let once = hub.companion().once();
        if !once.taken(id) {
            once.begin(
                id,
                (command.sent, ide_core::clock::now_ms_f64()),
                crate::cloud::run_once::Sort::Lasting,
            );
            let ids = hub.companion().identity().ids();
            let agents = crate::sessions::running(hub.agents()).expect("the agents answer");
            let noted = (id, &command.action, &[][..]);
            super::prompt_lines::noting(hub, &ids, &agents, noted, super::commands::unknown);
        }
        once.end(id, &super::commands::unknown());
    }

    fn sky(&self) -> &Sky {
        &self.sky
    }

    fn advance(&mut self, by: Duration) {
        self.cx.advance(by);
    }

    /// The submissions, each with whether the iPhone heard it delivered and its row, after a last read. Every
    /// submission either was delivered, in which case it reached an agent once and its row went or waits for its line,
    /// or shows why not on its row, one shown unclear having reached an agent at most once; the agents took as many
    /// prompts as were delivered or went out while unclear, so none ran twice or unheard.
    fn verdict(&mut self) -> Vec<(Submission, usize, Option<Sending>)> {
        if self.server.is_some() {
            self.read_direct();
        }
        self.stand_in_caught_up();
        let mut executed = std::mem::take(&mut self.executed);
        if let Some(server) = &self.server {
            executed.add(server.executed(false));
        }
        if let Some((sent, images)) = history::received(&self.agent_dir()) {
            executed.sent = sent;
            executed.images = images;
        }
        let rows = self.phone.rows(self.now());
        let mut verdict = Vec::new();
        let mut expected = 0;
        for submission in &self.submissions {
            let sent = executed.sent.get(&submission.text).copied().unwrap_or(0);
            let row = rows.get(&submission.id).map(|shown| shown.state.clone());
            let delivered = (self.phone.heard.iter())
                .any(|(id, delivery)| *id == submission.id && *delivery == Delivery::Delivered);
            assert!(sent <= 1, "{submission:?} went out to the agent {sent} times");
            let unclear = row == Some(Sending::Unclear);
            assert!(
                delivered || sent == 0 || unclear,
                "{submission:?} went out without the iPhone hearing so or showing it unclear"
            );
            expected += if delivered { 1 } else { sent };
            match (&row, delivered) {
                (None | Some(Sending::Pending), true)
                | (Some(Sending::Refused(_) | Sending::Unsent(_) | Sending::Unclear), false) => {}
                _ => panic!("{submission:?} was delivered: {delivered}, and its row shows {row:?}"),
            }
            verdict.push((submission.clone(), usize::from(delivered), row));
        }
        assert_eq!(
            executed.taken, expected,
            "the agents took {} prompts for {expected} delivered or shown unclear after they went",
            executed.taken
        );
        self.executed = executed;
        verdict
    }
}
