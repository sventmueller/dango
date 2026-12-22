use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use ide_core::{LockIgnoringPoison, LockRepairing};
use ide_rpc::{Place, Receiver, RequestId, SendError, Transport};
use ide_server_common::seats::Seat;
use ide_session::{Command, HandleCall};
use ide_wire::capability::{self, CI, ORDERS, PHONE, TERMINALS, WINDOW};
use ide_wire::session::{Kind, Verb};
use ide_wire::{
    Answered, Call, Capabilities, ClientInfo, Content, Event, Expected, FACTORY_SESSIONS, Incoming, Limits, Message,
    Reach, Refusal, Reply, SERVER_SESSIONS, TerminalSpec, Welcome, refusal,
};

use crate::agents::{Caller, Clock};
use crate::factory::OnSession;
use crate::hub::{Ending, Hub};
use crate::origin::Origin;
use crate::restart_gate::Admitted;

/// A question of the server to the client, which waits for its answer; it hears `None` when the client did not answer
/// in time or went away.
pub(crate) struct Asked {
    heard: Heard,
    expected: Expected,
}

/// Who hears a client's answer, `None` when none came.
pub(crate) type Heard = Box<dyn FnOnce(Option<Content>) + Send>;

impl ide_rpc::Call for Asked {
    fn closed(self) {
        (self.heard)(None);
    }
    fn expired(self, _: RequestId, _: &Transport<Self>) {
        (self.heard)(None);
    }
}

impl Asked {
    /// Takes the client's answer, where a refusal counts as none.
    fn answered(self, answer: Answered) {
        (self.heard)(match answer.read(self.expected) {
            Ok(Reply::Answer(answer)) => answer,
            _ => None,
        });
    }
}

/// How long a client that promised signs of life may stay silent before the server ends its connection (E472); the apps
/// call every 20 seconds (`src/server_agents/health.rs`, `ide-companion-ios`, `direct/pool.rs`).
const SILENCE: Duration = Duration::from_secs(90);

/// What answers one call, on whatever thread has the answer.
type Answering = Box<dyn FnOnce(Reply) + Send>;

/// The name `serve.rs` knows the connection's calls by.
pub(crate) type NoCall = Asked;

/// One client's connection: its handshake, its events, and what it asks.
pub(crate) struct Connection {
    /// The connection itself, for the answers that come from other threads, which must not keep it alive.
    me: Weak<Connection>,
    hub: Weak<Hub>,
    origin: Origin,
    id: OnceLock<u64>,
    info: Mutex<Option<ClientInfo>>,
    transport: OnceLock<Arc<Transport<Asked>>>,
    stream: OnceLock<std::os::unix::net::UnixStream>,
    /// What the client can do, as the handshake found it.
    can: OnceLock<Capabilities>,
    /// The client's clock against the server's, as its hello told.
    clock: OnceLock<Clock>,
    /// Whether the client showed that it sends signs of life.
    alive: AtomicBool,
    /// Its place among the connections its listener serves, given back as it ends.
    seat: Mutex<Option<Seat>>,
}

impl Connection {
    pub(crate) fn new(hub: &Arc<Hub>, origin: Origin) -> Arc<Connection> {
        Arc::new_cyclic(|me| Connection {
            me: me.clone(),
            hub: Arc::downgrade(hub),
            origin,
            id: OnceLock::new(),
            info: Mutex::new(None),
            transport: OnceLock::new(),
            stream: OnceLock::new(),
            can: OnceLock::new(),
            clock: OnceLock::new(),
            alive: AtomicBool::new(false),
            seat: Mutex::new(None),
        })
    }

    /// Holds `seat` until the connection ends.
    pub(crate) fn seat(&self, seat: Seat) {
        *self.seat.lock_repairing("the connection's seat", |_| {}) = Some(seat);
    }

    /// Gives the connection its id and socket, before its transport reads the first call.
    pub(crate) fn attach(&self, id: u64, stream: std::os::unix::net::UnixStream) {
        let _ = self.id.set(id);
        let _ = self.stream.set(stream);
    }

    /// Ends the connection; the reader thread holds a clone of the socket, so only a shutdown ends it for both sides.
    fn close(&self, transport: &Transport<Asked>) {
        transport.close();
        if let Some(stream) = self.stream.get() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }

    /// How long the client may send nothing before its connection ends, as an iPhone app that left the front and a Mac
    /// that sleeps or lost its network never close theirs; `None` for one that does not name
    /// [`capability::HEARTBEAT`], which may be silent without being gone. Behind the socket, as over an ssh bridge, a
    /// client may be a command that sends none, so there the first sign counts.
    fn silence(&self) -> Option<Duration> {
        let counts = matches!(self.origin, Origin::Device(_)) || self.alive.load(Ordering::Relaxed);
        (counts && self.can(capability::HEARTBEAT)).then_some(SILENCE)
    }

    /// What the server takes of the client.
    fn limits(&self) -> Limits {
        let silence = self.can(capability::HEARTBEAT).then_some(SILENCE);
        Limits {
            silence_ms: silence.map(|silence| u64::try_from(silence.as_millis()).unwrap_or(u64::MAX)),
            once_ms: Some(crate::agents::LIFETIME),
            ..crate::limits::own_for(self.can(capability::PIECES))
        }
    }

    /// Ends the connection once what waits to be sent is written: nothing the client sends is read any more.
    fn hang_up(&self) {
        if let Some(stream) = self.stream.get() {
            let _ = stream.shutdown(std::net::Shutdown::Read);
        }
    }

    /// Takes a sign of life of the client, which from the first on has to send the next in time.
    fn lives(&self) {
        if self.alive.swap(true, Ordering::Relaxed) {
            return;
        }
        if let Some(silence) = self.silence() {
            self.end_when_silent(silence);
        }
    }

    /// Tells the agents of a sign of life of the client where nothing waits for it, so that it has what went out before.
    fn tell_alive(&self, hub: &Hub) {
        if (self.transport.get()).is_some_and(|transport| transport.waiting().0 == 0) {
            hub.agents().lives(self.id());
        }
    }

    /// The client's clock against the server's.
    fn clock(&self) -> Clock {
        self.clock.get().copied().unwrap_or(Clock::UNKNOWN)
    }

    fn end_when_silent(&self, silence: Duration) {
        if let Some(stream) = self.stream.get()
            && let Err(error) = stream.set_read_timeout(Some(silence))
        {
            ide_core::diag::report("server", format!("cannot limit a client's silence: {error}"));
        }
    }

    /// Where the client comes from.
    pub(crate) fn origin(&self) -> &Origin {
        &self.origin
    }

    /// Whether the client can do `name`, as far as the handshake told.
    pub(crate) fn can(&self, name: &str) -> bool {
        self.can.get().is_some_and(|known| known.can(name))
    }

    /// Who the client is, once its handshake succeeded.
    pub(crate) fn info(&self) -> Option<ClientInfo> {
        self.info.lock_ignoring_poison().clone()
    }

    /// Whether the client shows windows the server takes for the user's: it names them, and it comes from where the
    /// user's own computer does (E468).
    pub(crate) fn has_windows(&self) -> bool {
        self.can(WINDOW) && self.origin.is_the_users()
    }

    /// Sends `event` once the handshake succeeded; a client that stopped reading loses the
    /// connection rather than holding up the server. One that does not name [`capability::EVENTS`] reads nothing
    /// between its calls.
    pub(crate) fn send_event(&self, event: Event) {
        if self.info().is_none() || !self.can(capability::EVENTS) {
            return;
        }
        if event.needs().is_some_and(|needed| !self.can(needed)) {
            return;
        }
        if matches!(event, Event::DevicesChanged { .. }) && matches!(self.origin, Origin::Device(_)) {
            return;
        }
        let place = crate::send_order::of_event(&event);
        self.send(&Message::Event(event), place);
    }

    /// Asks the client the question `call` of `addon` and hands its answer to `heard`, `None` when none came within
    /// `wait`.
    pub(crate) fn ask(&self, addon: &str, call: Content, wait: Duration, heard: Heard) {
        let Some(transport) = self
            .transport
            .get()
            .filter(|_| self.can(addon) && self.can(capability::EVENTS))
        else {
            return heard(None);
        };
        let id = transport.next_id();
        let addon = addon.to_owned();
        let call = Call::Addon { addon, call };
        let expected = call.expects();
        // A failed call drops `heard`, which its caller hears as no answer.
        let frame = match (Message::Call { id: id.get(), call }).to_frame() {
            Ok(frame) => frame,
            Err(error) => return ide_core::diag::report("server: a question to a client cannot be written", &error),
        };
        match transport.call(id, frame, wait, Asked { heard, expected }) {
            Ok(()) => {}
            Err(SendError::TooLarge) => {
                ide_core::diag::report("server", "a question to a client is larger than it takes");
            }
            Err(SendError::Congested | SendError::Closed) => self.close(transport),
        }
    }

    fn send(&self, message: &Message, place: Place) {
        let Some(transport) = self.transport.get() else {
            return;
        };
        match message.to_frame() {
            Ok(frame) => self.send_frame(transport, frame, place),
            Err(error) => {
                ide_core::diag::report("server: a message to a client cannot be written", &error);
                self.close(transport);
            }
        }
    }

    /// Sends `frame`, or ends the connection, after which the client reads anew what it would have missed.
    fn send_frame(&self, transport: &Transport<Asked>, frame: Vec<u8>, place: Place) {
        if let Err(why) = transport.send_at(place, frame) {
            if why == SendError::TooLarge {
                ide_core::diag::report("server", "a message to a client is larger than it takes");
            }
            self.close(transport);
        }
    }

    /// Answers call `id` in the room the transport keeps for answers, so it gets through behind a queue full of events.
    fn reply(&self, id: i64, reply: Reply) {
        self.reply_at(Place::control(), id, reply);
    }

    /// Answers call `id` at `place`; an answer the queue does not take ends the connection, as the client would wait for
    /// it until its deadline (E473).
    fn reply_at(&self, place: Place, id: i64, reply: Reply) {
        let Some(transport) = self.transport.get() else {
            return;
        };
        let why = match (Message::Reply { id, reply }).to_frame() {
            Ok(frame) if transport.carries(frame.len()) => return self.send_frame(transport, frame, place),
            Ok(_) => too_large(),
            Err(error) => unwritable(&error),
        };
        self.send(
            &Message::Reply {
                id,
                reply: Reply::Refused(why),
            },
            place,
        );
    }

    /// Answers call `id` at `place`, which the client asks again where the queue has no room for the answer now.
    fn reply_or_put_off(&self, place: Place, id: i64, reply: Reply) {
        let Some(transport) = self.transport.get() else {
            return;
        };
        let why = match (Message::Reply { id, reply }).to_frame() {
            Ok(frame) if transport.carries(frame.len()) => match transport.send_at(place, frame) {
                Ok(()) => return,
                Err(SendError::Congested) => Refusal::of(refusal::BUSY),
                Err(SendError::TooLarge) => too_large(),
                Err(SendError::Closed) => return self.close(transport),
            },
            Ok(_) => too_large(),
            Err(error) => unwritable(&error),
        };
        if let Some(hub) = self.hub.upgrade() {
            hub.agents().went_unheard(self.id());
        }
        self.reply_at(place, id, Reply::Refused(why));
    }

    /// What answers call `id` at `place` from another thread; nothing once the connection is gone. One that `may_wait`
    /// is refused for now where its answer finds no room.
    fn answering(&self, place: Place, id: i64, may_wait: bool, admitted: Option<Admitted>) -> Answering {
        let connection = Weak::clone(&self.me);
        Box::new(move |reply| {
            drop(admitted);
            match connection.upgrade() {
                Some(connection) if may_wait => connection.reply_or_put_off(place, id, reply),
                Some(connection) => connection.reply_at(place, id, reply),
                None => {}
            }
        })
    }

    fn hello(&self, hub: &Hub, id: i64, hello: ide_wire::Hello) {
        let protocol = match ide_wire::negotiate(&hello) {
            Ok(protocol) => protocol,
            Err(why) => {
                self.reply(id, Reply::Refused(why));
                return self.hang_up();
            }
        };
        if let Some(transport) = self.transport.get() {
            crate::limits::keep_to(transport, &hello.limits, &hello.capabilities);
        }
        let _ = self.can.set(hello.capabilities);
        if let Some(silence) = self.silence() {
            self.end_when_silent(silence);
        }
        if let Some(now) = hello.now_ms {
            let _ = (self.clock).set(Clock::told(now, crate::cloud::bridge::now_ms()));
        }
        let limits = self.limits();
        *self.info.lock_ignoring_poison() = Some(ClientInfo {
            kind: self.origin.kind(hello.kind),
            version: hello.version,
        });
        let welcome = Welcome {
            limits,
            ..Welcome::new(hub.instance(), hub.version(), protocol, hub.offers())
        };
        // Urgent like the answer to a sign of life the client sent right behind its hello, which else passes it.
        self.reply_at(Place::control().urgent(), id, Reply::Welcome(welcome));
        hub.greeted(self);
    }

    /// Restarts the server, with `if_idle` only where nothing runs in it.
    fn restart(&self, hub: &Hub, id: i64, if_idle: bool) -> Option<Ending> {
        if if_idle && let Err(running) = hub.reserve_restart() {
            self.reply(id, Reply::Refused(running.into()));
            return None;
        }
        self.reply(id, Reply::Done);
        Some(Ending::Restart)
    }

    fn answer(&self, hub: &Hub, id: i64, call: Call) -> Option<Ending> {
        let greeted = self.info().is_some();
        match call {
            Call::Hello(_) if greeted => {
                self.refuse(id, refusal::OUT_OF_TURN, "the handshake happened already");
                None
            }
            Call::Hello(hello) => {
                self.hello(hub, id, hello);
                None
            }
            call if !greeted && !matches!(call, Call::Unknown(_)) => {
                self.refuse(id, refusal::OUT_OF_TURN, "the handshake must come first");
                None
            }
            call if let Reach::Local(what) = call.reach()
                && matches!(self.origin, Origin::Device(_)) =>
            {
                let why = format!("{what} is not offered over the network");
                self.refuse(id, refusal::LOCAL_ONLY, why);
                None
            }
            call => {
                let admitted = crate::restart_gate::begins_work(&call).then(|| hub.enter());
                self.carry_out(hub, id, call, admitted)
            }
        }
    }

    fn refuse(&self, id: i64, code: &str, why: impl Into<String>) {
        self.reply(id, Reply::Refused(Refusal::coded(code, why)));
    }

    /// Carries out `call` of a client that shook hands, holding `admitted` until it is answered.
    fn carry_out(&self, hub: &Hub, id: i64, call: Call, admitted: Option<Admitted>) -> Option<Ending> {
        let place = crate::send_order::of_answer(&call);
        let may_wait = crate::reading::may_come_again(&call);
        match call {
            Call::Status => {
                self.tell_alive(hub);
                self.reply_at(place, id, Reply::Status(hub.everything_running().told_in(hub.status())));
                None
            }
            Call::Restart { if_idle } => self.restart(hub, id, if_idle),
            Call::Shutdown => {
                self.reply(id, Reply::Done);
                Some(Ending::Quit)
            }
            Call::Ping => {
                self.lives();
                self.tell_alive(hub);
                let instance = hub.instance().to_string();
                self.reply_at(place, id, Reply::Pong { instance });
                None
            }
            Call::StartSession { .. }
            | Call::Session { .. }
            | Call::SessionHandle { .. }
            | Call::After(_)
            | Call::EndSession { .. }
            | Call::SessionList => {
                let answer = self.answering(place, id, may_wait, admitted);
                self.answer_session(hub, call, answer);
                None
            }
            Call::PairingCode
            | Call::Devices
            | Call::RevokeDevice { .. }
            | Call::Network
            | Call::SetNetwork(_)
            | Call::EnrollDevice { .. } => {
                self.reply(id, hub.network().answer(call));
                None
            }
            Call::Addon { addon, call } if addon == ORDERS => {
                let answer = self.answering(place, id, may_wait, admitted);
                self.answer_factory(hub, &call, answer);
                None
            }
            Call::Addon { addon, .. } if ![PHONE, WINDOW, CI].contains(&addon.as_str()) => {
                self.refuse(id, refusal::UNKNOWN, format!("the server has no `{addon}`"));
                None
            }
            Call::Unknown(name) => {
                self.reply(id, Reply::Refused(crate::bridge::unknown(&name)));
                None
            }
            Call::Addon { .. }
            | Call::Workspaces
            | Call::CreateWorkspace(_)
            | Call::RemoveWorkspace { .. }
            | Call::RenameWorkspace { .. }
            | Call::MoveWorkspace { .. }
            | Call::TrustWorkspace { .. }
            | Call::BrowseFolders { .. }
            | Call::Tabs { .. }
            | Call::OpenTab(_)
            | Call::StartTab { .. }
            | Call::CloseTab { .. }
            | Call::RenameTab { .. }
            | Call::MoveTab { .. }
            | Call::RegisterTab(_) => {
                self.answer_companion(id, call, admitted);
                None
            }
            Call::OpenTerminal { spec, once } => {
                let answer = self.answering(place, id, may_wait, admitted);
                let open = |answer: Answering| answer(open_terminal(hub, spec));
                let once = (TERMINALS, once.as_str(), self.clock());
                (hub.agents()).elsewhere_once(self.origin.actor(), once, &|_| true, answer, open);
                None
            }
            call => {
                let reply = answer_terminal(hub, call);
                drop(admitted);
                self.reply(id, reply);
                None
            }
        }
    }
}

/// Whether the answer `reply` of a call is still true: a tab that runs no more or as another session or terminal, as
/// after a restart of the server, is asked for anew when its call comes again, while one that was closed stays closed.
fn still_holds(hub: &Hub, reply: &Reply) -> bool {
    match reply {
        Reply::Tab(entry) if entry.runs() => (hub.tabs().entry_of(&entry.id))
            .is_none_or(|now| now.runs() && (now.session, now.terminal) == (entry.session, entry.terminal)),
        _ => true,
    }
}

/// Whether the factory runs session `id`.
fn is_factory(id: u64) -> bool {
    (FACTORY_SESSIONS + 1..=SERVER_SESSIONS).contains(&id)
}

/// Answers `call` of the client of `connection`; one that waits for agents or a client runs on a thread of its own, so the
/// connection's reader takes the answers it may wait for.
fn answer_aside(hub: Arc<Hub>, connection: u64, call: Call, answer: Answering) {
    if !crate::bridge::is_slow(&call) {
        return answer(crate::bridge::answer(&hub, connection, call));
    }
    let work = move |answer: Answering| answer(crate::bridge::answer(&hub, connection, call));
    ide_core::thread::detach_answering("server-companion", answer, work, |answer, error| {
        ide_core::diag::report("server", format!("no thread for a client's call: {error}"));
        let why = "the server has no thread for the call; it did not run";
        answer(Reply::refused_as(refusal::NOT_RUN, why));
    });
}

fn too_large() -> Refusal {
    Refusal::coded(refusal::TOO_LARGE, "the answer is too large for the connection")
}

fn unwritable(error: &serde_json::Error) -> Refusal {
    ide_core::diag::report("server: an answer cannot be written", error);
    Refusal::coded(refusal::FAILED, format!("the answer cannot be written: {error}"))
}

/// Starts the terminal of `spec`, unless nothing may run in its folder, as for a tab's (E478).
fn open_terminal(hub: &Hub, spec: TerminalSpec) -> Reply {
    if !crate::agents::may_run_in(hub, &spec.cwd) {
        return Reply::refused_as(refusal::UNTRUSTED, crate::cloud::open::not_trusted());
    }
    match hub.terminals().open(spec) {
        Ok(opened) => Reply::Terminal(opened),
        Err(error) => Reply::refused_as(refusal::NOT_STARTED, format!("the terminal did not start: {error}")),
    }
}

fn answer_terminal(hub: &Hub, call: Call) -> Reply {
    let terminals = hub.terminals();
    match call {
        Call::Resize { id, columns, rows } => done_if(terminals.resize(id, columns, rows), id),
        Call::CloseTerminal { id } => done_if(terminals.close(id), id),
        Call::Terminals => Reply::Terminals(terminals.asked(hub)),
        Call::Attach { .. } => Reply::refused_as(refusal::OUT_OF_TURN, "attaching takes a connection of its own"),
        _ => Reply::refused("not a terminal call"),
    }
}

impl Connection {
    /// Hands a session call to the registry's thread, which answers it once the session did, or to the factory where its
    /// session is one of the factory's; what it answers reads as the result of the call's method.
    fn answer_session(&self, hub: &Hub, call: Call, answer: Answering) {
        let agents = hub.agents();
        let caller = Caller {
            client: self.id(),
            actor: self.origin.actor(),
            here: matches!(self.origin, Origin::Local),
        };
        let verb = match &call {
            Call::After(earlier) => Verb::named(&earlier.method),
            call => call.verb(),
        };
        let answer: Answering = match verb {
            Some(verb) => Box::new(move |reply| answer(verb.told(reply))),
            None => answer,
        };
        match call {
            Call::Session { id, .. } | Call::SessionHandle { id, .. } | Call::EndSession { id } if is_factory(id) => {
                self.answer_factory_session(hub, id, call, answer);
            }
            Call::StartSession { launch, once } => {
                agents.start_once(caller, (&once, self.clock()), &launch, answer);
            }
            Call::Session { id, command, once } => match once {
                Some(once) => agents.command_once((caller, id), &command, (&once, self.clock()), answer),
                None => agents.command(caller, id, &command, answer),
            },
            Call::SessionHandle { id, call, once } => match once {
                Some(once) => agents.handle_once((caller.actor, id), &call, (&once, self.clock()), answer),
                None => agents.handle(id, &call, answer),
            },
            Call::After(earlier) => agents.after(earlier, self.clock(), &|reply| still_holds(hub, reply), answer),
            Call::EndSession { id } => agents.end_by(caller, id, answer),
            _ => agents.session_list(answer),
        }
    }

    /// Hands a call on the factory's session `id` to the factory, one that changes something at most once where it
    /// carries an id of the client.
    fn answer_factory_session(&self, hub: &Hub, id: u64, call: Call, answer: Answering) {
        let asked = match call {
            Call::Session { command, once, .. } => command.read_call::<Command>().map(|command| {
                let once = once.filter(|_| !command.reads());
                (
                    OnSession::Command(Box::new(command), self.origin.actor()),
                    once,
                    Kind::Command,
                )
            }),
            Call::SessionHandle { call, once, .. } => call.read_call::<HandleCall>().map(|call| {
                let once = once.filter(|_| !call.reads());
                (OnSession::Handle(Box::new(call)), once, Kind::Agent)
            }),
            _ => Ok((OnSession::End, None, Kind::Command)),
        };
        let (asked, once, kind) = match asked {
            Ok(asked) => asked,
            Err(why) => return answer(Reply::Refused(why)),
        };
        let client = self.id();
        let run = move |answer: Answering| {
            let ends = matches!(asked, OnSession::End);
            let answered = move |answered: Option<Content>| {
                answer(match answered {
                    _ if ends => Reply::Done,
                    Some(answered) => Reply::Answer(Some(answered)),
                    None => Reply::refused_as(refusal::GONE, "the server runs no such session"),
                });
            };
            hub.factory_session(client, id, asked, Box::new(answered));
        };
        match once {
            Some(once) => {
                let once = (crate::agents::key_of_kind(kind), once.as_str(), self.clock());
                (hub.agents()).elsewhere_once(self.origin.actor(), once, &|_| true, answer, run);
            }
            None => run(answer),
        }
    }

    /// Hands `call` to the factory, at most once where it carries an id of the client; an order it has no answer for did
    /// not change, so that call may come again.
    fn answer_factory(&self, hub: &Hub, call: &Content, answer: Answering) {
        let call = match hub.read_factory_call(call) {
            Ok(call) => call,
            Err(why) => return answer(Reply::Refused(why)),
        };
        let once = call.once().map(str::to_owned);
        let run = move |answer: Answering| {
            let answered = move |answered: Option<Content>| {
                answer(match answered {
                    Some(answered) => Reply::Answer(Some(answered)),
                    None => Reply::refused_as(refusal::GONE, "the factory did not take the call"),
                });
            };
            hub.factory_call(call, Box::new(answered));
        };
        let Some(once) = once else {
            return run(answer);
        };
        let once = (ORDERS, once.as_str(), self.clock());
        (hub.agents()).elsewhere_once(self.origin.actor(), once, &|_| true, answer, run);
    }

    /// Answers a call about the iPhone, the workspaces or the tabs, at most once where it makes a tab under an id of the
    /// client.
    fn answer_companion(&self, id: i64, call: Call, admitted: Option<Admitted>) {
        let Some(hub) = self.hub.upgrade() else {
            return;
        };
        let answer = self.answering(Place::control(), id, false, admitted);
        let once = match &call {
            Call::OpenTab(_) | Call::StartTab { .. } => call.earlier(),
            _ => None,
        };
        let (connection, clock, served) = (self.id(), self.clock(), Arc::clone(&hub));
        let run = move |answer| answer_aside(served, connection, call, answer);
        match once
            .as_ref()
            .and_then(|earlier| Some((crate::agents::key_of(&earlier.method)?, &earlier.once)))
        {
            Some((of, once)) => {
                let once = (of, once.as_str(), clock);
                let holds = |reply: &Reply| still_holds(&hub, reply);
                (hub.agents()).elsewhere_once(self.origin.actor(), once, &holds, answer, run);
            }
            None => run(answer),
        }
    }

    fn id(&self) -> u64 {
        self.id.get().copied().unwrap_or_default()
    }
}

fn done_if(known: bool, id: u64) -> Reply {
    if known {
        Reply::Done
    } else {
        Reply::refused_as(refusal::GONE, format!("there is no terminal {id}"))
    }
}

impl Receiver<Asked> for Connection {
    fn receive(&self, transport: &Arc<Transport<Asked>>, body: &[u8]) {
        // The first call can arrive before `Transport::start` returned the transport to the accepting thread.
        let _ = self.transport.set(Arc::clone(transport));
        let Some(hub) = self.hub.upgrade() else {
            self.close(transport);
            return;
        };
        match Incoming::read(body) {
            Incoming::Call { id, call: Ok(call) } => {
                if let Some(ending) = self.answer(&hub, id, call) {
                    hub.end(ending);
                }
            }
            Incoming::Call { id, call: Err(why) } => self.unreadable(id, why),
            Incoming::Reply { id, reply } => {
                if let Some(asked) = transport.take(RequestId::new(id)) {
                    asked.answered(reply);
                }
            }
            Incoming::Event(_) => {}
            Incoming::Refused(why) => {
                ide_core::diag::report("server", format!("a client could not read a message: {why}"));
            }
            Incoming::Invalid(why) => {
                ide_core::diag::report("server", format!("a client sent what the server cannot read: {why}"));
                self.send(&Message::Refused(why), Place::control());
                if self.info().is_none() {
                    self.hang_up();
                }
            }
        }
    }

    fn ended(&self) {
        // Free before the hub is told, so a watcher that hears of the client's going finds its seat free.
        self.seat.lock_repairing("the connection's seat", |_| {}).take();
        self.forget_connection();
    }
}

impl Connection {
    /// Answers a call it cannot read with why (E434) and ends a connection whose hello it is,
    /// as without a hello the connection has no use.
    fn unreadable(&self, id: i64, why: Refusal) {
        let is_hello = why.is(refusal::BAD_HELLO) || why.is(refusal::NO_COMMON_PROTOCOL);
        self.reply(id, Reply::Refused(why));
        if is_hello && self.info().is_none() {
            self.hang_up();
        }
    }

    fn forget_connection(&self) {
        if let (Some(hub), Some(id)) = (self.hub.upgrade(), self.id.get()) {
            hub.remove(*id);
        }
    }
}

#[cfg(test)]
mod tests;
