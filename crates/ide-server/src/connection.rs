use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_rpc::{Receiver, RequestId, Transport};
use ide_wire::{Ask, Call, ClientInfo, ClientKind, Event, Message, Reply, Status};

use crate::hub::{Ending, Hub};

/// A question of the server to the client, waiting for its [`Call::Answer`]; it hears `None` when the client did not
/// answer in time or went away.
pub(crate) struct Asked(Box<dyn FnOnce(Option<String>) + Send>);

impl ide_rpc::Call for Asked {
    fn closed(self) {
        (self.0)(None);
    }
    fn expired(self, _: RequestId, _: &Transport<Self>) {
        (self.0)(None);
    }
}

/// How long an iPhone may stay silent before the server ends its connection; the app calls every 20 seconds while it is
/// in front (`ide-companion-ios`, `direct/pool.rs`).
const PHONE_SILENCE: Duration = Duration::from_secs(60);

/// The name `serve.rs` knows the connection's calls by.
pub(crate) type NoCall = Asked;

/// One client's connection: its handshake, its numbered events, and what it asks.
pub(crate) struct Connection {
    hub: Weak<Hub>,
    id: OnceLock<u64>,
    info: Mutex<Option<ClientInfo>>,
    transport: OnceLock<Arc<Transport<Asked>>>,
    stream: OnceLock<std::os::unix::net::UnixStream>,
    seq: AtomicU64,
    /// The protocol agreed in the handshake, 0 before it.
    protocol: AtomicU32,
}

impl Connection {
    pub(crate) fn new(hub: &Arc<Hub>) -> Arc<Connection> {
        Arc::new(Connection {
            hub: Arc::downgrade(hub),
            id: OnceLock::new(),
            info: Mutex::new(None),
            transport: OnceLock::new(),
            stream: OnceLock::new(),
            seq: AtomicU64::new(0),
            protocol: AtomicU32::new(0),
        })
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

    /// Ends the connection once the client sent nothing for [`PHONE_SILENCE`]: an iPhone app that left the front is
    /// suspended without closing its connection.
    fn end_when_silent(&self) {
        if let Some(stream) = self.stream.get()
            && let Err(error) = stream.set_read_timeout(Some(PHONE_SILENCE))
        {
            ide_core::diag::report("server", format!("cannot limit the iPhone's silence: {error}"));
        }
    }

    /// The protocol agreed in the handshake, 0 before it.
    pub(crate) fn protocol(&self) -> u32 {
        self.protocol.load(Ordering::Relaxed)
    }

    /// Who the client is, once its handshake succeeded.
    pub(crate) fn info(&self) -> Option<ClientInfo> {
        self.info.lock_ignoring_poison().clone()
    }

    /// Sends `event` with the next number, once the handshake succeeded; a client that stopped reading loses the
    /// connection rather than holding up the server. The iPhone only calls and reads no events between its calls.
    pub(crate) fn send_event(&self, event: Event) {
        if self.info().is_none_or(|info| info.kind == ClientKind::Phone) {
            return;
        }
        if self.protocol.load(Ordering::Relaxed) < event.protocol() {
            return;
        }
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        self.send(&Message::Event { seq, event });
    }

    /// Asks the client `ask` and hands its answer to `done`, `None` when none came within `wait`.
    pub(crate) fn ask(&self, ask: Ask, wait: Duration, done: Box<dyn FnOnce(Option<String>) + Send>) {
        let Some(transport) = self.transport.get().filter(|_| self.info().is_some()) else {
            return done(None);
        };
        let id = transport.next_id();
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let frame = Message::Event {
            seq,
            event: Event::Ask { id: id.get(), ask },
        }
        .to_frame();
        let asked = Asked(done);
        // A failed call drops `done`, which its caller hears as no answer.
        if transport.call(id, frame, wait, asked).is_err() {
            self.close(transport);
        }
    }

    fn send(&self, message: &Message) {
        if let Some(transport) = self.transport.get()
            && transport.send(message.to_frame()).is_err()
        {
            self.close(transport);
        }
    }

    /// Answers call `id` in the room the transport keeps for answers, so it gets through behind a queue full of events.
    fn reply(&self, id: i64, reply: Reply) {
        if let Some(transport) = self.transport.get()
            && transport.send_control(Message::Reply { id, reply }.to_frame()).is_err()
        {
            self.close(transport);
        }
    }

    fn hello(&self, hub: &Hub, id: i64, hello: ide_wire::Hello) {
        match ide_wire::negotiate(&hello) {
            Ok(protocol) => {
                if hello.client == ClientKind::Phone {
                    self.end_when_silent();
                }
                self.protocol.store(protocol, Ordering::Relaxed);
                *self.info.lock_ignoring_poison() = Some(ClientInfo {
                    kind: hello.client,
                    version: hello.version,
                });
                self.reply(
                    id,
                    Reply::Welcome(ide_wire::Welcome {
                        instance: hub.instance().to_string(),
                        version: hub.version().to_string(),
                        protocol,
                    }),
                );
                hub.greeted(self);
            }
            Err(reason) => self.reply(
                id,
                Reply::Refused {
                    reason: reason.to_string(),
                },
            ),
        }
    }

    fn restart_if_idle(&self, hub: &Hub, id: i64) -> Option<Ending> {
        let running = hub.everything_running();
        if running.is_empty() {
            self.reply(id, Reply::Done);
            return Some(Ending::Restart);
        }
        self.reply(id, Reply::Status(working(hub, running)));
        None
    }

    fn answer(&self, hub: &Hub, id: i64, call: Call) -> Option<Ending> {
        let greeted = self.info().is_some();
        match call {
            Call::Hello(hello) => {
                if greeted {
                    self.reply(id, refused("the handshake happened already"));
                } else {
                    self.hello(hub, id, hello);
                }
                None
            }
            _ if !greeted => {
                self.reply(id, refused("the handshake must come first"));
                None
            }
            Call::Status => {
                self.reply(id, Reply::Status(working(hub, hub.everything_running())));
                None
            }
            Call::RestartIfIdle => self.restart_if_idle(hub, id),
            Call::Shutdown => {
                self.reply(id, Reply::Done);
                Some(Ending::Quit)
            }
            Call::Restart => {
                self.reply(id, Reply::Done);
                Some(Ending::Restart)
            }
            Call::Answer { id: asked, answer } => {
                if let Some(transport) = self.transport.get()
                    && let Some(waiting) = transport.take(RequestId::new(asked))
                {
                    (waiting.0)(answer);
                }
                self.reply(id, Reply::Done);
                None
            }
            Call::Ping => {
                let instance = hub.instance().to_string();
                self.reply(id, Reply::Pong { instance });
                None
            }
            Call::StartSession(_)
            | Call::Session { .. }
            | Call::SessionHandle { .. }
            | Call::StartSessionOnce { .. }
            | Call::SessionOnce { .. }
            | Call::SessionHandleOnce { .. }
            | Call::SessionList
            | Call::EndSession { .. }
            | Call::Sessions => {
                self.answer_session(hub, id, call);
                None
            }
            Call::PairingCode
            | Call::Devices
            | Call::RevokeDevice { .. }
            | Call::Network
            | Call::SetNetwork(_)
            | Call::PairDevice { .. }
            | Call::NotOverNetwork { .. } => {
                self.reply(id, hub.network().answer(call));
                None
            }
            Call::Factory(call) => {
                self.answer_factory(hub, id, call);
                None
            }
            Call::ReportWorkspaces(_)
            | Call::Workspaces
            | Call::CreateWorkspace(_)
            | Call::RemoveWorkspace { .. }
            | Call::RenameWorkspace { .. }
            | Call::MoveWorkspace { .. }
            | Call::TrustWorkspace { .. }
            | Call::BrowseFolders { .. }
            | Call::CompanionSnapshot
            | Call::CompanionThread { .. }
            | Call::CompanionCommand(_)
            | Call::CompanionBridge
            | Call::Tabs { .. }
            | Call::OpenTab(_)
            | Call::StartTab { .. }
            | Call::CloseTab { .. }
            | Call::RenameTab { .. }
            | Call::MoveTab { .. }
            | Call::RegisterTab(_) => {
                self.answer_companion(id, call);
                None
            }
            call => {
                self.reply(id, answer_terminal(hub, call));
                None
            }
        }
    }
}

fn answer_terminal(hub: &Hub, call: Call) -> Reply {
    let terminals = hub.terminals();
    match call {
        Call::OpenTerminal(spec) => match terminals.open(spec) {
            Ok(id) => Reply::Terminal {
                id,
                pid: terminals
                    .list()
                    .iter()
                    .find(|info| info.id == id)
                    .map_or(0, |info| info.pid),
            },
            Err(error) => refused(&format!("the terminal did not start: {error}")),
        },
        Call::Resize { id, columns, rows } => done_if(terminals.resize(id, columns, rows), id),
        Call::CloseTerminal { id } => done_if(terminals.close(id), id),
        Call::Terminals => Reply::Terminals(terminals.list()),
        Call::Attach { .. } => refused("attaching takes a connection of its own"),
        _ => refused("not a terminal call"),
    }
}

impl Connection {
    /// Hands a session call to the registry's thread, which answers it once the session did.
    fn answer_session(&self, hub: &Hub, id: i64, call: Call) {
        let Some(transport) = self.transport.get().cloned() else {
            return;
        };
        let answer: crate::agents::Answer = Box::new(move |reply| {
            let _ = transport.send_control(Message::Reply { id, reply }.to_frame());
        });
        let agents = hub.agents();
        match call {
            Call::StartSession(launch) => agents.start(launch, answer),
            Call::Session { id, command } => agents.command(self.id(), id, command, answer),
            Call::SessionHandle { id, call } => agents.handle(id, call, answer),
            Call::StartSessionOnce { key, launch } => agents.start_once(&key, launch, answer),
            Call::SessionOnce { id, command, once } => agents.command_once(self.id(), id, command, &once, answer),
            Call::SessionHandleOnce { id, call, once } => agents.handle_once(id, call, &once, answer),
            Call::SessionList => agents.session_list(answer),
            Call::EndSession { id } => agents.end(id, answer),
            _ => agents.list(answer),
        }
    }

    /// Hands a factory call to the factory, which answers it once its runtime did.
    fn answer_factory(&self, hub: &Hub, id: i64, call: String) {
        let Some(transport) = self.transport.get().cloned() else {
            return;
        };
        let answer = Box::new(move |reply: Option<String>| {
            let _ = transport.send_control(
                Message::Reply {
                    id,
                    reply: Reply::Answer(reply),
                }
                .to_frame(),
            );
        });
        hub.factory_call(self.id(), call, answer);
    }

    /// Asks the client the factory's question `ask` and hands its answer to `done`, `None` when none came within
    /// `wait`.
    pub(crate) fn ask_factory(&self, ask: String, wait: Duration, done: Box<dyn FnOnce(Option<String>) + Send>) {
        let Some(transport) = self.transport.get().filter(|_| self.info().is_some()) else {
            return done(None);
        };
        let id = transport.next_id();
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let frame = Message::Event {
            seq,
            event: Event::FactoryAsk { id: id.get(), ask },
        }
        .to_frame();
        if transport.call(id, frame, wait, Asked(done)).is_err() {
            self.close(transport);
        }
    }

    /// Answers a call about the iPhone or the workspaces; one that waits for agents or a client runs on a thread of its
    /// own, so this connection's reader takes the answers it may wait for.
    fn answer_companion(&self, id: i64, call: Call) {
        let (Some(transport), Some(hub)) = (self.transport.get().cloned(), self.hub.upgrade()) else {
            return;
        };
        let (connection, kind) = (self.id(), self.info().map(|info| info.kind));
        if !crate::bridge::is_slow(&call) {
            let reply = crate::bridge::answer(&hub, connection, kind, call);
            let _ = transport.send_control(Message::Reply { id, reply }.to_frame());
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("server-companion".into())
            .spawn(move || {
                let reply = crate::bridge::answer(&hub, connection, kind, call);
                let _ = transport.send_control(Message::Reply { id, reply }.to_frame());
            });
        if let Err(error) = spawned {
            eprintln!("ide-server: no thread for the iPhone's call: {error}");
        }
    }

    /// Asks the Mac client to carry out the iPhone's `action`, sent as the iPhone's command `command`, and hands its
    /// answer to `done`, `None` when none came within `wait`.
    pub(crate) fn ask_companion(
        &self,
        action: String,
        command: Option<String>,
        wait: Duration,
        done: Box<dyn FnOnce(Option<String>) + Send>,
    ) {
        let Some(transport) = self.transport.get().filter(|_| self.info().is_some()) else {
            return done(None);
        };
        let id = transport.next_id();
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let frame = Message::Event {
            seq,
            event: Event::CompanionAsk {
                id: id.get(),
                action,
                command,
            },
        }
        .to_frame();
        if transport.call(id, frame, wait, Asked(done)).is_err() {
            self.close(transport);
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
        refused(&format!("there is no terminal {id}"))
    }
}

/// The server's status with the work `running` in it.
fn working(hub: &Hub, running: Vec<String>) -> Status {
    Status {
        running: Some(running),
        ..hub.status()
    }
}

fn refused(reason: &str) -> Reply {
    Reply::Refused {
        reason: reason.to_string(),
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
        match Message::from_body(body) {
            Ok(Message::Call { id, call }) => {
                if let Some(ending) = self.answer(&hub, id, call) {
                    hub.end(ending);
                }
            }
            Ok(_) => self.close(transport),
            Err(error) => self.unreadable(transport, body, &error),
        }
    }

    fn ended(&self) {
        self.forget_connection();
    }
}

impl Connection {
    /// Answers a call it cannot read with why, to a client that knows the answer (E434); anything else that cannot
    /// be read ends the connection.
    fn unreadable(&self, transport: &Transport<Asked>, body: &[u8], error: &serde_json::Error) {
        let greeted = self.protocol.load(Ordering::Relaxed);
        match ide_wire::unreadable_call(body) {
            Some((id, reason)) if greeted >= ide_wire::SESSIONS_PROTOCOL => self.reply(id, Reply::Malformed { reason }),
            Some((id, reason)) if greeted > 0 => {
                self.reply(id, refused(&format!("the server cannot read the call: {reason}")))
            }
            _ => {
                ide_core::diag::report("server", format!("a client sent what the server cannot read: {error}"));
                self.close(transport);
            }
        }
    }

    fn forget_connection(&self) {
        if let (Some(hub), Some(id)) = (self.hub.upgrade(), self.id.get()) {
            hub.remove(*id);
        }
    }
}
