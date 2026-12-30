use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use ide_core::{LockIgnoringPoison, LockRepairing};
use ide_rpc::{Place, Receiver, RequestId, SendError, Transport};
use ide_server_common::seats::{Seat, Seats};
use ide_wire::capability::{self, WINDOW};
use ide_wire::{
    Answered, Call, Capabilities, ClientInfo, Content, Event, Expected, Incoming, Limits, Message, Refusal, Reply,
    Welcome, refusal,
};

use crate::agents::{Clock, Told};
use crate::clients::{Client, Heard};
use crate::hub::{Ending, Hub};
use crate::origin::Origin;
use crate::restart_gate::Admitted;

mod dispatch;
mod order_services;

#[cfg(test)]
pub(crate) use dispatch::take_report;

/// A question of the server to the client, which waits for its answer; it hears `None` when the client did not answer
/// in time or went away.
pub(crate) struct Asked {
    heard: Heard,
    expected: Expected,
}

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

/// How long a client that promised signs of life may stay silent before the server ends its connection; the apps call
/// every 20 seconds (`ide-server-sessions/src/health.rs`, `ide-companion-ios`, `direct/pool.rs`).
const SILENCE: Duration = Duration::from_secs(90);

/// How many slow calls of one client run at once, more than an app sends that starts all its tabs again.
const ASIDE: usize = 64;

/// The name `serve.rs` knows the connection's calls by.
pub(crate) type NoCall = Asked;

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
    /// The threads its slow calls run on.
    aside: Seats,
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
            aside: Seats::new(ASIDE),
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

    /// Whether the client can do `name`, as far as the handshake told.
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
    /// it until its deadline.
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
    fn answering(&self, place: Place, id: i64, may_wait: bool, admitted: Option<Admitted>) -> Told {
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
            let _ = (self.clock).set(Clock::told(now, ide_core::clock::now_ms_f64()));
        }
        let limits = self.limits();
        *self.info.lock_ignoring_poison() = Some(ClientInfo {
            kind: self.origin.kind(hello.kind),
            version: hello.version,
        });
        // Before the welcome, as what it offers depends on whose app it is.
        if (self.has_windows() || matches!(self.origin, Origin::Local))
            && let Some(stream) = self.stream.get()
        {
            crate::tools::app_came(hub, self.id(), stream, self.has_windows());
        }
        let welcome = Welcome {
            limits,
            ..Welcome::new(hub.instance(), hub.version(), protocol, self.offers(hub))
        };
        // Urgent like the answer to a sign of life the client sent right behind its hello, which else passes it.
        self.reply_at(Place::control().urgent(), id, Reply::Welcome(welcome));
        hub.greeted(self);
    }

    /// What `hub` offers this client.
    fn offers(&self, hub: &Hub) -> Capabilities {
        let offers = hub.offers();
        if crate::central::reaches(hub, self.id()) {
            offers
        } else if crate::central::talks(hub, self.id()) {
            offers.without(capability::MAC_SOURCES).without(capability::MAC_CONTROL)
        } else {
            offers
                .without(capability::CENTRAL)
                .without(capability::MAC_SOURCES)
                .without(capability::MAC_CONTROL)
        }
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

    fn refuse(&self, id: i64, code: &str, why: impl Into<String>) {
        self.reply(id, Reply::Refused(Refusal::coded(code, why)));
    }

    fn id(&self) -> u64 {
        self.id.get().copied().unwrap_or_default()
    }
}

impl Client for Connection {
    fn origin(&self) -> &Origin {
        &self.origin
    }

    fn info(&self) -> Option<ClientInfo> {
        self.info.lock_ignoring_poison().clone()
    }

    fn has_windows(&self) -> bool {
        self.can(WINDOW) && self.origin.is_the_users()
    }

    /// A client that stopped reading loses the connection rather than holding up the server. One that does not name [`capability::EVENTS`] reads nothing
    /// between its calls.
    fn send_event(&self, event: Event) {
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

    fn can(&self, addon: &str) -> bool {
        self.can.get().is_some_and(|known| known.can(addon))
    }

    fn ask(&self, addon: &str, call: Content, wait: Duration, heard: Heard) {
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
}

fn too_large() -> Refusal {
    Refusal::coded(refusal::TOO_LARGE, "the answer is too large for the connection")
}

fn unwritable(error: &serde_json::Error) -> Refusal {
    ide_core::diag::report("server: an answer cannot be written", error);
    Refusal::coded(refusal::FAILED, format!("the answer cannot be written: {error}"))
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
    /// Answers a call it cannot read with why and ends a connection whose hello it is, as without a hello the
    /// connection has no use.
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
