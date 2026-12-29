//! How the app, the command line, the ssh bridge and other servers talk to Dango's server (docs/phase-22.md): a
//! [`Client`] over the socket of `ide-wire` or a stream a caller opened, and [`handover`] for a server of 1.0.48.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_rpc::{Receiver, RequestId, SendError, Transport};
use ide_wire::{
    Answered, Call, ClientKind, Content, Earlier, Event, Expected as Read, Hello, Incoming, Message, Refusal, Reply,
    Welcome, refusal,
};

mod error;
pub mod handover;
pub mod remote;
mod session;
mod tabs;
#[cfg(test)]
mod tests;
mod turns;

pub use error::{AskError, CallError, ConnectError};
pub use session::SessionOutcome;
pub use tabs::{TabChange, TabOpening};
pub use turns::{Expected, Front, Turn, Turns};

struct Waiting {
    heard: Sender<Result<Reply, AskError>>,
    expected: ide_wire::Expected,
}

impl Waiting {
    fn answered(self, answer: Answered) {
        let reply = answer
            .read(self.expected)
            .map_err(|error| AskError::Unreadable(error.to_string()));
        let _ = self.heard.send(reply);
    }
}

impl ide_rpc::Call for Waiting {
    fn closed(self) {
        let _ = self.heard.send(Err(AskError::Closed));
    }
    fn expired(self, _: RequestId, _: &Transport<Self>) {
        let _ = self.heard.send(Err(AskError::Expired));
    }
    fn unsent(self, _: RequestId, _: &Transport<Self>) {
        let _ = self.heard.send(Err(AskError::NotSent));
    }
}

/// What the server asks this client, which [`Client::answer`] answers.
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    id: i64,
    /// The add-on it belongs to, one of those the client named.
    pub addon: String,
    pub call: Content,
}

/// What came in beside the answers.
enum News {
    Event(Event),
    Question(Question),
    Ended,
}

type Listener<T> = Box<dyn Fn(T) + Send + Sync>;

/// Who listens, and what came before anyone did, as the events that follow the handshake at once.
#[derive(Default)]
struct Listeners {
    events: Option<Listener<Option<Event>>>,
    questions: Option<Listener<Question>>,
    early: Vec<News>,
}

impl Listeners {
    fn hear(&mut self, news: News) {
        match (news, &self.events, &self.questions) {
            (News::Event(event), Some(listener), _) => listener(Some(event)),
            (News::Ended, Some(listener), _) => listener(None),
            (News::Question(question), _, Some(listener)) => listener(question),
            (news, ..) if matches!(news, News::Ended) || self.early.len() < EARLY_NEWS => self.early.push(news),
            _ => {}
        }
    }

    /// Hands on what came early to those who listen by now.
    fn catch_up(&mut self) {
        for news in std::mem::take(&mut self.early) {
            self.hear(news);
        }
    }
}

/// News kept for a listener that is not there yet.
const EARLY_NEWS: usize = 1024;

struct Heard {
    listeners: Mutex<Listeners>,
    stream: std::os::unix::net::UnixStream,
}

impl Heard {
    fn hear(&self, news: News) {
        self.listeners.lock_ignoring_poison().hear(news);
    }

    /// Ends the connection of `transport`; its reader thread holds a clone of the socket, so only a shutdown ends that
    /// thread and lets the server see the end.
    fn end(&self, transport: &Transport<Waiting>) {
        transport.close();
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }

    /// Answers the server's call `id`; an answer the queue does not take ends the connection, as the server would wait
    /// for it until its deadline.
    fn answer(&self, transport: &Transport<Waiting>, id: i64, reply: Reply) {
        let send = |reply| (Message::Reply { id, reply }.to_frame()).map(|frame| transport.send_control(frame));
        let sent = match send(reply) {
            Ok(Err(SendError::TooLarge)) => {
                let why = "the answer is too large for the connection";
                send(Reply::refused_as(refusal::TOO_LARGE, why))
            }
            Err(error) => send(Reply::refused_as(
                refusal::FAILED,
                format!("the answer cannot be written: {error}"),
            )),
            sent => sent,
        };
        let why = match sent {
            Ok(Ok(())) => return,
            Ok(Err(why)) => why.to_string(),
            Err(error) => error.to_string(),
        };
        ide_core::diag::report("server", format!("an answer did not go out: {why}"));
        self.end(transport);
    }
}

impl Receiver<Waiting> for Heard {
    fn receive(&self, transport: &Arc<Transport<Waiting>>, body: &[u8]) {
        match Incoming::read(body) {
            Incoming::Reply { id, reply } => {
                if let Some(waiting) = transport.take(RequestId::new(id)) {
                    waiting.answered(reply);
                }
            }
            // What a newer server reports and this client does not know, it goes without.
            Incoming::Event(Event::Unknown(_)) => {}
            Incoming::Event(event) => self.hear(News::Event(event)),
            Incoming::Call { id, call } => match call {
                Ok(Call::Addon { addon, call }) => self.hear(News::Question(Question { id, addon, call })),
                Ok(_) => {
                    let why = "a client takes no such call";
                    self.answer(transport, id, Reply::refused_as(refusal::UNKNOWN, why));
                }
                Err(why) => self.answer(transport, id, Reply::Refused(why)),
            },
            Incoming::Refused(why) => {
                ide_core::diag::report("server", format!("the server could not read a message: {why}"));
            }
            Incoming::Invalid(why) => {
                ide_core::diag::report("server", format!("the server sent what cannot be read: {why}"));
            }
        }
    }

    fn ended(&self) {
        self.hear(News::Ended);
    }
}

/// The threads and the socket of a connection, which end with it, also where the handshake fails.
struct Link {
    transport: Arc<Transport<Waiting>>,
    heard: Arc<Heard>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.heard.end(&self.transport);
    }
}

/// A connection to the server after a successful handshake.
pub struct Client {
    link: Link,
    welcome: Box<Welcome>,
    /// The calls under a client's id that went out on this connection and whose end is not known here, so a repeat
    /// asks after them instead of sending them again.
    went_out: Mutex<HashSet<Earlier>>,
    turns: Turns,
}

impl Client {
    /// Connects to the server at `endpoint` and introduces itself as `kind` at `version`.
    pub fn connect(endpoint: &ide_wire::Endpoint, kind: ClientKind, version: &str) -> Result<Client, ConnectError> {
        Client::reach(|| endpoint.connect(), kind, version)
    }

    /// Connects over the stream `open` gives. Where the server ends the connection on the hello instead of answering
    /// it, as one of 1.0.48 does, a second stream tells whether it is such a server; one that starts, ends or is busy
    /// is not taken for it, as only the older one welcomes the hello of then.
    pub fn reach(
        open: impl Fn() -> std::io::Result<std::os::unix::net::UnixStream>,
        kind: ClientKind,
        version: &str,
    ) -> Result<Client, ConnectError> {
        Client::reach_for(open, kind, version, &[])
    }

    /// [`Client::reach`] for a client that also names `more` add-ons than one of its kind does.
    pub fn reach_for(
        open: impl Fn() -> std::io::Result<std::os::unix::net::UnixStream>,
        kind: ClientKind,
        version: &str,
        more: &[&str],
    ) -> Result<Client, ConnectError> {
        let connected = Client::introduced(open()?, Client::hello(kind.clone(), version, more));
        if matches!(connected, Err(ConnectError::Handshake(CallError::Closed)))
            && let Ok(stream) = open()
            && let Ok(status) = handover::status(stream, kind, version)
        {
            return Err(ConnectError::Older(Box::new(status)));
        }
        connected
    }

    /// Runs the handshake on a stream that already reaches a server: one end of a pair whose other end is an ssh
    /// bridge's standard input and output, or the plain side of a network connection.
    pub fn over(
        stream: std::os::unix::net::UnixStream,
        kind: ClientKind,
        version: &str,
    ) -> Result<Client, ConnectError> {
        Client::introduced(stream, Client::hello(kind, version, &[]))
    }

    fn hello(kind: ClientKind, version: &str, more: &[&str]) -> Hello {
        let hello = Hello::new(kind, version);
        Hello {
            limits: ide_server_common::limits::own(),
            capabilities: hello.capabilities.clone().with(more),
            ..hello
        }
    }

    fn introduced(stream: std::os::unix::net::UnixStream, hello: Hello) -> Result<Client, ConnectError> {
        let input = stream.try_clone()?;
        let output = stream.try_clone()?;
        let heard = Arc::new(Heard {
            listeners: Mutex::default(),
            stream,
        });
        let receiver: Arc<dyn Receiver<Waiting>> = heard.clone();
        let transport = Transport::start_joining(input, output, receiver, "server", "link")?;
        let link = Link { transport, heard };
        let hello = Call::Hello(hello);
        let expected = hello.expects();
        let reply = call(&link.transport, hello, expected, HANDSHAKE).map_err(|error| match error {
            AskError::Refused(why) => ConnectError::Refused(why),
            error => ConnectError::Handshake(error.into()),
        })?;
        let Reply::Welcome(welcome) = reply else {
            return Err(ConnectError::NoWelcome);
        };
        ide_server_common::limits::keep_to(&link.transport, &welcome.limits, &welcome.capabilities);
        Ok(Client {
            link,
            welcome: Box::new(welcome),
            went_out: Mutex::default(),
            turns: Turns::default(),
        })
    }

    /// The turns whole threads take on this connection, held by who asks for one.
    pub fn turns(&self) -> &Turns {
        &self.turns
    }

    /// What the server said in the handshake.
    pub fn welcome(&self) -> &Welcome {
        &self.welcome
    }

    /// How long the server may be asked after a call by its id, well inside the time it remembers one; `None` where it
    /// does not say how long that is.
    pub fn remembers_for(&self) -> Option<Duration> {
        let remembered = Duration::from_millis(self.welcome.limits.once_ms?);
        Some(remembered - remembered / 6)
    }

    /// Sends `call` and waits for its answer until nothing of either moved for `timeout`.
    pub fn call(&self, call: Call, timeout: Duration) -> Result<Reply, CallError> {
        self.ask(call, timeout).map_err(CallError::from)
    }

    /// [`Client::call`] with the reasons for no usable answer told apart; what the server does not offer is not sent.
    pub fn ask(&self, call: Call, timeout: Duration) -> Result<Reply, AskError> {
        if let Some(needed) = call.needs().filter(|needed| !self.can(needed)) {
            let why = format!("it does not offer `{needed}`");
            return Err(AskError::Unsupported(Refusal::coded(refusal::UNKNOWN, why)));
        }
        let expected = call.expects();
        self::call(&self.link.transport, call, expected, timeout)
    }

    /// Asks what became of `call`, which went out as `earlier` before; its answer is the call's own.
    fn ask_after(&self, call: &Call, earlier: Earlier, timeout: Duration) -> Result<Reply, AskError> {
        self::call(&self.link.transport, Call::After(earlier), call.expects(), timeout)
    }

    /// Asks the server's add-on `addon`, such as [`ide_wire::capability::ORDERS`], what `call` is for it; `None` where
    /// it has no answer.
    pub fn addon(
        &self,
        addon: &str,
        call: &impl serde::Serialize,
        timeout: Duration,
    ) -> Result<Option<Content>, AskError> {
        let call = Content::of(call)
            .map_err(|error| AskError::Unsupported(Refusal::coded(refusal::MALFORMED, error.to_string())))?;
        let addon = addon.to_owned();
        match self.ask(Call::Addon { addon, call }, timeout)? {
            Reply::Answer(answer) => Ok(answer),
            other => Err(AskError::Unreadable(format!(
                "an answer the call does not take: {other:?}"
            ))),
        }
    }

    /// Whether the server can do `name`, one of [`ide_wire::capability`].
    pub fn can(&self, name: &str) -> bool {
        self.welcome.capabilities.can(name)
    }

    /// Hands every event to `listener`, on the connection's reader thread; `None` once the connection ended.
    pub fn on_event(&self, listener: impl Fn(Option<Event>) + Send + Sync + 'static) {
        let mut listeners = self.link.heard.listeners.lock_ignoring_poison();
        listeners.events = Some(Box::new(listener));
        listeners.catch_up();
    }

    /// Hands every question of the server to `listener`, on the connection's reader thread.
    pub fn on_question(&self, listener: impl Fn(Question) + Send + Sync + 'static) {
        let mut listeners = self.link.heard.listeners.lock_ignoring_poison();
        listeners.questions = Some(Box::new(listener));
        listeners.catch_up();
    }

    /// Answers the server's `question`, with `None` where this client has no answer.
    pub fn answer(&self, question: &Question, answer: Option<Content>) {
        (self.link.heard).answer(&self.link.transport, question.id, Reply::Answer(answer));
    }

    /// Whether the connection still carries messages.
    pub fn is_open(&self) -> bool {
        self.link.transport.is_open()
    }
}

/// How long the server may take to answer the handshake.
const HANDSHAKE: Duration = Duration::from_secs(5);

fn call(transport: &Transport<Waiting>, call: Call, expected: Read, timeout: Duration) -> Result<Reply, AskError> {
    let (heard, answer) = mpsc::channel();
    let id = transport.next_id();
    let place = ide_server_common::send_order::of_call(&call);
    let frame = (Message::Call { id: id.get(), call }.to_frame()).map_err(|error| {
        let why = format!("the call cannot be written: {error}");
        AskError::Refused(Refusal::coded(refusal::FAILED, why))
    })?;
    let too_large = || {
        let why = "the call is too large for the connection";
        AskError::Refused(Refusal::coded(refusal::TOO_LARGE, why))
    };
    if !transport.carries(frame.len()) {
        return Err(too_large());
    }
    let waiting = Waiting { heard, expected };
    (transport.call_at(place, id, frame, timeout, waiting)).map_err(|error| match error {
        SendError::TooLarge => too_large(),
        SendError::Congested | SendError::Closed => AskError::NotSent,
    })?;
    match answer.recv().map_err(|_| AskError::Closed)?? {
        Reply::Refused(why) if why.is(refusal::UNKNOWN) || why.is(refusal::MALFORMED) => {
            Err(AskError::Unsupported(why))
        }
        Reply::Refused(why) => Err(AskError::Refused(why)),
        reply => Ok(reply),
    }
}
