//! The envelope: JSON-RPC 2.0, in which either side sends requests with an id of its own counting, the server sends
//! notifications, and every request is answered once. Nothing unknown in a message harms the connection (docs/phase-32.md,
//! E482): an unknown method is named, a known one whose params do not fit is refused, and only then is anything parsed.

use std::borrow::Cow;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;

use crate::capability::is_core;
use crate::handshake::{Protocols, in_common};
use crate::method::Method;
use crate::refusal::RpcError;
use crate::reply::Outcome;
use crate::session::{self, Kind};
use crate::{Call, Content, Event, Expected, Refusal, Reply, refusal};

/// The server numbers its agent sessions after this, so a client tells them from those of its own registry.
pub const SERVER_SESSIONS: u64 = 1 << 48;

/// The Software Factory numbers the sessions of its orders after this, below [`SERVER_SESSIONS`], so a call with such a
/// number goes to it.
pub const FACTORY_SESSIONS: u64 = 1 << 47;

const VERSION: &str = "2.0";
/// The one call whose form never changes, so that every version can refuse every other.
const HELLO: &str = "connection/hello";

/// What one side sends.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// A request the other side answers once with a [`Message::Reply`] of the same id.
    Call { id: i64, call: Call },
    /// The answer to the request `id` of the other side.
    Reply { id: i64, reply: Reply },
    /// Something the server reports on its own.
    Event(Event),
    /// The refusal of a frame that holds no request with an id.
    Refused(Refusal),
}

#[derive(Serialize)]
struct Request<'a, T> {
    jsonrpc: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<i64>,
    #[serde(flatten)]
    method: &'a T,
}

#[derive(Serialize)]
struct Response<'a> {
    jsonrpc: &'static str,
    id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Outcome<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<RpcError>,
}

fn request(id: Option<i64>, method: &impl Serialize) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec(&Request {
        jsonrpc: VERSION,
        id,
        method,
    })
}

/// The request or notification `content` of the add-on `addon`.
fn addon_request(id: Option<i64>, addon: &str, content: &Content) -> serde_json::Result<Vec<u8>> {
    let method = Method::split(content.text())?;
    let name = Cow::Owned(format!("{addon}/{}", method.name));
    let params = method.params;
    request(id, &Method { name, params })
}

/// The request `call` on a session, to which it goes under an id of the client's as `to` says.
fn session_request(id: i64, kind: Kind, to: (u64, Option<&str>), call: &Content) -> serde_json::Result<Vec<u8>> {
    let (name, params) = session::request(kind, to, call)?;
    let name = Cow::Borrowed(name);
    let params = Some(params.raw());
    request(Some(id), &Method { name, params })
}

fn response(id: Option<i64>, reply: &Reply) -> serde_json::Result<Vec<u8>> {
    let (result, error) = match reply {
        Reply::Refused(why) => (None, Some(why.into())),
        reply => (Some(Outcome(reply)), None),
    };
    serde_json::to_vec(&Response {
        jsonrpc: VERSION,
        id,
        result,
        error,
    })
}

impl Message {
    /// The frame's body, or why it cannot be written, such as a value that is no JSON or a variant that never travels.
    pub fn to_body(&self) -> serde_json::Result<Vec<u8>> {
        match self {
            Message::Call {
                id,
                call: Call::Addon { addon, call },
            } => addon_request(Some(*id), addon, call),
            Message::Call {
                id,
                call:
                    Call::Session {
                        id: of,
                        command: call,
                        once,
                    },
            } => session_request(*id, Kind::Command, (*of, once.as_deref()), call),
            Message::Call {
                id,
                call: Call::SessionHandle { id: of, call, once },
            } => session_request(*id, Kind::Agent, (*of, once.as_deref()), call),
            Message::Call { id, call } => request(Some(*id), call),
            Message::Event(Event::Addon { addon, event }) => addon_request(None, addon, event),
            Message::Event(event) => request(None, event),
            Message::Reply { id, reply } => response(Some(*id), reply),
            Message::Refused(why) => response(None, &Reply::Refused(why.clone())),
        }
    }

    /// The whole frame, header included, or why its body cannot be written.
    pub fn to_frame(&self) -> serde_json::Result<Vec<u8>> {
        self.to_body().map(|body| ide_process::framing::frame(&body))
    }
}

/// What a frame of the other side holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// A request, or why it cannot be read, which is its answer.
    Call { id: i64, call: Result<Call, Refusal> },
    /// The answer to the request `id` of this side.
    Reply { id: i64, reply: Answered },
    /// A notification.
    Event(Event),
    /// The other side refused a frame of this one without saying which.
    Refused(Refusal),
    /// The frame holds no message, for this reason.
    Invalid(Refusal),
}

/// An answer as it came: a result reads only as what its call expects.
#[derive(Debug, Clone, PartialEq)]
pub struct Answered(pub Result<Content, Refusal>);

impl Answered {
    /// The reply it is to the call that `expects` it.
    pub fn read(self, expected: Expected) -> serde_json::Result<Reply> {
        match self.0 {
            Ok(result) => expected.read(&result),
            Err(why) => Ok(expected.refused(why)),
        }
    }
}

/// A body with its parts left as JSON, so what they carry is taken over rather than parsed on the way.
#[derive(Deserialize)]
struct Envelope<'a> {
    #[serde(borrow)]
    jsonrpc: Cow<'a, str>,
    #[serde(borrow, default)]
    id: Option<&'a RawValue>,
    #[serde(default)]
    method: Option<String>,
    #[serde(borrow, default)]
    params: Option<&'a RawValue>,
    #[serde(borrow, default, deserialize_with = "even_null")]
    result: Option<&'a RawValue>,
    #[serde(default)]
    error: Option<RpcError>,
}

/// A part that is there, also where it is `null`.
fn even_null<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<&'de RawValue>, D::Error> {
    <&RawValue>::deserialize(deserializer).map(Some)
}

impl Incoming {
    /// Reads a frame's body.
    pub fn read(body: &[u8]) -> Incoming {
        Incoming::try_read(body).unwrap_or_else(Incoming::Invalid)
    }

    fn try_read(body: &[u8]) -> Result<Incoming, Refusal> {
        let invalid = |why: &str| Refusal::coded(refusal::INVALID, why);
        if body.trim_ascii_start().first() == Some(&b'[') {
            return Err(invalid("a frame holds one message, batches are not taken"));
        }
        let envelope: Envelope<'_> = serde_json::from_slice(body).map_err(|error| match error.classify() {
            serde_json::error::Category::Data => invalid(&error.to_string()),
            _ => Refusal::coded(refusal::NO_JSON, error.to_string()),
        })?;
        if envelope.jsonrpc != VERSION {
            return Err(invalid("the frame holds no JSON-RPC 2.0"));
        }
        let id = match envelope.id {
            Some(id) => Some(serde_json::from_str::<i64>(id.get()).map_err(|_| invalid("an id is a whole number"))?),
            None => None,
        };
        if let Some(name) = envelope.method {
            let method = Method {
                name: Cow::Owned(name),
                params: envelope.params,
            };
            return Ok(match id {
                Some(id) => Incoming::Call {
                    id,
                    call: read_call(&method),
                },
                None => Incoming::Event(read_event(&method)),
            });
        }
        let reply = match (envelope.result, envelope.error) {
            (_, Some(error)) => Err(Refusal::from(error)),
            (Some(result), None) => {
                Ok(Content::from_text(result.get().to_owned()).map_err(|error| invalid(&error.to_string()))?)
            }
            (None, None) => return Err(invalid("the frame holds neither a method nor an answer")),
        };
        match (id, reply) {
            (Some(id), reply) => Ok(Incoming::Reply {
                id,
                reply: Answered(reply),
            }),
            (None, Err(why)) => Ok(Incoming::Refused(why)),
            (None, Ok(_)) => Err(invalid("a result names the request it answers")),
        }
    }
}

/// The add-on the method belongs to with what it carries for it, `None` for one of the core's own.
fn of_addon(method: &Method<'_>) -> Option<(String, serde_json::Result<Content>)> {
    let (subject, verb) = method.subject().filter(|(subject, _)| !is_core(subject))?;
    let method = Method {
        name: Cow::Borrowed(verb),
        params: method.params,
    };
    Some((subject.to_owned(), method.joined()))
}

fn read_call(method: &Method<'_>) -> Result<Call, Refusal> {
    if let Some((addon, call)) = of_addon(method) {
        let call = call.map_err(|error| Refusal::coded(refusal::MALFORMED, error.to_string()))?;
        return Ok(Call::Addon { addon, call });
    }
    if let Some(call) = session::read(method) {
        return call;
    }
    match method.read() {
        Err(why) if method.name == HELLO => Err(unreadable_hello(method, &why)),
        Err(why) if why.is(refusal::UNKNOWN) => Ok(Call::Unknown(method.name.to_string())),
        read => read,
    }
}

/// The refusal of a hello that reads only in part: of another protocol it may hold anything beside its `protocols`.
fn unreadable_hello(method: &Method<'_>, why: &Refusal) -> Refusal {
    #[derive(serde::Deserialize)]
    struct Spoken {
        protocols: Protocols,
    }
    let spoken = method
        .params
        .and_then(|params| serde_json::from_str::<Spoken>(params.get()).ok());
    match spoken.map(|spoken| in_common(spoken.protocols)) {
        Some(Err(foreign)) => foreign,
        _ => Refusal::coded(refusal::BAD_HELLO, format!("the server cannot read the hello: {why}")),
    }
}

fn read_event(method: &Method<'_>) -> Event {
    match of_addon(method) {
        Some((addon, Ok(event))) => Event::Addon { addon, event },
        Some((addon, Err(_))) => Event::Unknown(addon),
        None => match method.read() {
            Ok(event) => event,
            Err(why) if why.is(refusal::UNKNOWN) => Event::Unknown(method.name.to_string()),
            Err(why) => Event::Unknown(why.reason),
        },
    }
}

#[cfg(test)]
mod tests;
