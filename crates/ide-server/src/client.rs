use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_rpc::{Receiver, RequestId, Transport};
use ide_wire::{Call, ClientKind, Event, Hello, Message, Reply, Welcome};
use splat_i18n::t;

mod session;
mod tabs;

pub use session::SessionOutcome;
pub use tabs::{TabChange, TabOpening};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallError {
    /// The connection ended first.
    Closed,
    /// The deadline passed first.
    Expired,
    /// The server refused, with its reason.
    Refused(String),
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CallError::Closed => f.write_str("the server closed the connection"),
            CallError::Expired => f.write_str("the server did not answer in time"),
            CallError::Refused(reason) => write!(f, "the server refused: {reason}"),
        }
    }
}

impl std::error::Error for CallError {}

/// Why a call of [`Client::ask`] got no answer it can use, told apart further than [`CallError`] (E428, E434).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskError {
    /// The connection was closed before the call went out, so it did not reach the server.
    NotSent,
    /// The connection ended after the call went out; whether it took effect is unknown.
    Closed,
    /// The deadline passed first; whether it took effect is unknown.
    Expired,
    /// The server refused, with its reason.
    Refused(String),
    /// The server could not read the call, as its protocol or format differs.
    Unsupported(String),
    /// The server's answer could not be read here, as one of a newer server's.
    Unreadable(String),
}

impl std::fmt::Display for AskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AskError::NotSent => f.write_str("the connection to the server is closed"),
            AskError::Closed => CallError::Closed.fmt(f),
            AskError::Expired => CallError::Expired.fmt(f),
            AskError::Refused(reason) => write!(f, "the server refused: {reason}"),
            AskError::Unsupported(reason) => write!(f, "the server cannot read the call: {reason}"),
            AskError::Unreadable(reason) => write!(f, "the server's answer cannot be read: {reason}"),
        }
    }
}

impl std::error::Error for AskError {}

impl From<AskError> for CallError {
    /// The error as a caller of [`Client::call`] knows it: an answer that cannot be read counts as none in time.
    fn from(error: AskError) -> CallError {
        match error {
            AskError::NotSent | AskError::Closed => CallError::Closed,
            AskError::Expired | AskError::Unreadable(_) => CallError::Expired,
            AskError::Refused(reason) | AskError::Unsupported(reason) => CallError::Refused(reason),
        }
    }
}

#[derive(Debug)]
pub enum ConnectError {
    /// The server's socket or address could not be reached, or the connection to it not be set up.
    Unreachable(std::io::Error),
    /// The server refused the handshake, which it does when it shares no protocol with this client.
    Refused(String),
    /// The connection ended, or stayed silent, before the handshake was done.
    Handshake(CallError),
    /// The server answered the handshake with something other than a welcome.
    NoWelcome,
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectError::Unreachable(error) => error.fmt(f),
            ConnectError::Refused(reason) => write!(f, "the server refused: {reason}"),
            ConnectError::Handshake(error) => error.fmt(f),
            ConnectError::NoWelcome => f.write_str("no welcome"),
        }
    }
}

impl std::error::Error for ConnectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ConnectError::Unreachable(error) => Some(error),
            ConnectError::Handshake(error) => Some(error),
            ConnectError::Refused(_) | ConnectError::NoWelcome => None,
        }
    }
}

impl ide_core::explain::Explain for ConnectError {
    fn explain(&self) -> String {
        let text = match self {
            ConnectError::Unreachable(_) => t("Der Server ist nicht erreichbar."),
            ConnectError::Refused(_) => t("Der Server spricht eine andere Protokollversion als diese App."),
            ConnectError::Handshake(CallError::Expired) => t("Der Server hat zu lange nicht geantwortet."),
            ConnectError::Handshake(_) | ConnectError::NoWelcome => t("Der Server antwortet nicht."),
        };
        text.to_string()
    }
}

impl From<std::io::Error> for ConnectError {
    fn from(error: std::io::Error) -> ConnectError {
        ConnectError::Unreachable(error)
    }
}

struct Waiting(Sender<Result<Reply, AskError>>);

impl ide_rpc::Call for Waiting {
    fn closed(self) {
        let _ = self.0.send(Err(AskError::Closed));
    }
    fn expired(self, _: RequestId, _: &Transport<Self>) {
        let _ = self.0.send(Err(AskError::Expired));
    }
}

type Listener = Box<dyn Fn(Option<Event>) + Send + Sync>;

struct Incoming {
    events: Mutex<Events>,
}

/// The listener, and what came before there was one, as the events that follow the handshake at once.
#[derive(Default)]
struct Events {
    listener: Option<Listener>,
    early: Vec<Option<Event>>,
}

impl Events {
    fn hear(&mut self, event: Option<Event>) {
        match &self.listener {
            Some(listener) => listener(event),
            None if self.early.len() < EARLY_EVENTS => self.early.push(event),
            None => {}
        }
    }
}

/// Events kept for a listener that is not there yet.
const EARLY_EVENTS: usize = 1024;

impl Receiver<Waiting> for Incoming {
    fn receive(&self, transport: &Arc<Transport<Waiting>>, body: &[u8]) {
        match Message::from_body(body) {
            Ok(Message::Reply { id, reply }) => {
                if let Some(waiting) = transport.take(RequestId::new(id)) {
                    let _ = waiting.0.send(Ok(reply));
                }
            }
            Ok(Message::Event { event, .. }) => {
                self.events.lock_ignoring_poison().hear(Some(event));
            }
            Ok(Message::Call { .. }) => transport.close(),
            Err(_) => match ide_wire::unreadable_reply(body) {
                Some((id, reason)) => {
                    if let Some(waiting) = transport.take(RequestId::new(id)) {
                        let _ = waiting.0.send(Err(AskError::Unreadable(reason)));
                    }
                }
                None => transport.close(),
            },
        }
    }

    fn ended(&self) {
        self.events.lock_ignoring_poison().hear(None);
    }
}

/// A connection to the server after a successful handshake.
pub struct Client {
    stream: std::os::unix::net::UnixStream,
    transport: Arc<Transport<Waiting>>,
    incoming: Arc<Incoming>,
    welcome: Welcome,
}

impl Client {
    /// Connects to the server at `endpoint` and introduces itself as `kind` at `version`.
    pub fn connect(endpoint: &ide_wire::Endpoint, kind: ClientKind, version: &str) -> Result<Client, ConnectError> {
        Client::over(endpoint.connect()?, kind, version)
    }

    /// Runs the handshake on a stream that already reaches a server: one end of a pair whose other end is an ssh
    /// bridge's standard input and output, or the plain side of a network connection.
    pub fn over(
        stream: std::os::unix::net::UnixStream,
        kind: ClientKind,
        version: &str,
    ) -> Result<Client, ConnectError> {
        Client::greet(stream, Hello::new(kind, version))
    }

    /// Connects as [`Client::connect`] does, offering protocols only up to `newest`, as an older client would; the
    /// server then answers it as one of that protocol (E443).
    pub fn connect_speaking(
        endpoint: &ide_wire::Endpoint,
        kind: ClientKind,
        version: &str,
        newest: u32,
    ) -> Result<Client, ConnectError> {
        let mut hello = Hello::new(kind, version);
        hello.protocols.1 = newest;
        Client::greet(endpoint.connect()?, hello)
    }

    fn greet(stream: std::os::unix::net::UnixStream, hello: Hello) -> Result<Client, ConnectError> {
        let input = stream.try_clone()?;
        let output = stream.try_clone()?;
        let incoming = Arc::new(Incoming {
            events: Mutex::new(Events::default()),
        });
        let receiver: Arc<dyn Receiver<Waiting>> = incoming.clone();
        let transport = Transport::start(input, output, receiver, "server", "link")?;
        let reply = call(&transport, Call::Hello(hello), HANDSHAKE).map_err(|error| match error {
            AskError::Refused(reason) => ConnectError::Refused(reason),
            error => ConnectError::Handshake(error.into()),
        })?;
        let Reply::Welcome(welcome) = reply else {
            transport.close();
            return Err(ConnectError::NoWelcome);
        };
        Ok(Client {
            stream,
            transport,
            incoming,
            welcome,
        })
    }

    /// What the server said in the handshake.
    pub fn welcome(&self) -> &Welcome {
        &self.welcome
    }

    /// Sends `call` and waits up to `timeout` for its answer.
    pub fn call(&self, call: Call, timeout: Duration) -> Result<Reply, CallError> {
        self::call(&self.transport, call, timeout).map_err(CallError::from)
    }

    /// [`Client::call`] with the reasons for no usable answer told apart.
    pub fn ask(&self, call: Call, timeout: Duration) -> Result<Reply, AskError> {
        self::call(&self.transport, call, timeout)
    }

    /// Whether the protocol agreed in the handshake is `protocol` or later, such as
    /// [`ide_wire::SESSIONS_PROTOCOL`] for the calls with a client's id.
    pub fn speaks(&self, protocol: u32) -> bool {
        self.welcome.protocol >= protocol
    }

    /// Hands every event to `listener`, on the connection's reader thread; `None` once the connection ended.
    pub fn on_event(&self, listener: impl Fn(Option<Event>) + Send + Sync + 'static) {
        let mut events = self.incoming.events.lock_ignoring_poison();
        for event in std::mem::take(&mut events.early) {
            listener(event);
        }
        events.listener = Some(Box::new(listener));
    }

    /// Whether the connection still carries messages.
    pub fn is_open(&self) -> bool {
        self.transport.is_open()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.transport.close();
        // The reader thread holds a clone of the socket, so only a shutdown lets the server see the end.
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}

/// How long the server may take to answer the handshake.
const HANDSHAKE: Duration = Duration::from_secs(5);

fn call(transport: &Transport<Waiting>, call: Call, timeout: Duration) -> Result<Reply, AskError> {
    let (tx, rx) = mpsc::channel();
    let id = transport.next_id();
    let ends = matches!(
        call,
        Call::EndSession { .. } | Call::CloseTerminal { .. } | Call::Answer { .. }
    );
    let frame = Message::Call { id: id.get(), call }.to_frame();
    let queued = if ends {
        transport.call_control(id, frame, timeout, Waiting(tx))
    } else {
        transport.call(id, frame, timeout, Waiting(tx))
    };
    queued.map_err(|_| AskError::NotSent)?;
    match rx.recv().map_err(|_| AskError::Closed)?? {
        Reply::Refused { reason } => Err(AskError::Refused(reason)),
        Reply::Malformed { reason } => Err(AskError::Unsupported(reason)),
        reply => Ok(reply),
    }
}
