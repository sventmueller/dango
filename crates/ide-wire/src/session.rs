//! The calls on a session as they cross the wire: every one a method of its own with the `session`, and the client's id
//! `once` where it has one, among its params, its answer's fields as the result and what the agent refused as an error
//! (docs/phase-32.md, E488). Behind the connection they are the enums `Command` and `HandleCall` of `ide-session`, which
//! this module joins to their methods by [`VERBS`], the one list of them, without reading what they carry.

mod verbs;

use std::collections::HashMap;
use std::fmt;

use serde::de::{Error as _, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serializer as _};
use serde_json::value::{RawValue, to_raw_value};

pub use verbs::VERBS;

use crate::method::Method;
use crate::{Call, Content, Refusal, Reply, refusal};

type Json<T> = serde_json::Result<T>;

/// The detail of a [`refusal::FAILED`] refusal with the agent's own error.
pub const WHY: &str = crate::stored_reply::WHY;

/// Which enum a method stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `ide_session::Command`.
    Command,
    /// `ide_session::HandleCall`.
    Agent,
}

/// What the result of a method holds of the reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Told {
    Nothing,
    /// The fields of what it carries.
    Fields,
    /// What it carries, in the field of this name.
    Field(&'static str),
    /// Where a prompt went, in the field [`WENT`] has for it, none where the server knows only that it went out; the
    /// same for every method that sends one, as an `once` may come back by another of them.
    Prompt,
    /// Whether the agent took it, in the field of this name, as a reply that may be missing.
    Whether(&'static str),
}

/// The replies to a prompt that went out, each with the field that holds what it carries.
const WENT: [(&str, &str); 2] = [("sent", "turn"), ("steered", "message")];
/// The reply to a prompt of which the server knows only that it went out.
const DONE: &str = "done";

/// A method on a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verb {
    /// Its name on the wire.
    pub method: &'static str,
    pub kind: Kind,
    /// The variants it is in its enum, one inside the other with dots between them.
    call: &'static str,
    /// Whether the last of them carries nothing.
    alone: bool,
    /// The variants the reply is in its own enum.
    reply: &'static str,
    /// Whether the reply holds how it went, so it may hold an error.
    fallible: bool,
    told: Told,
}

/// The entries of the object `json`.
fn object(json: &str) -> Json<HashMap<String, Box<RawValue>>> {
    serde_json::from_str(json)
}

/// The variant `json` is, with what it carries.
fn variant(json: &str) -> Json<(String, Option<Box<RawValue>>)> {
    if json.trim_start().starts_with('"') {
        return Ok((serde_json::from_str(json)?, None));
    }
    let mut fields = object(json)?.into_iter();
    match (fields.next(), fields.next()) {
        (Some((name, carried)), None) => Ok((name, Some(carried))),
        _ => Err(serde_json::Error::custom("one variant was expected")),
    }
}

/// The variant `name` with what it carries as JSON.
fn wrapped(name: &str, carried: &str) -> String {
    format!(r#"{{"{name}":{carried}}}"#)
}

/// What [`Kind::Agent`] calls of the management carry beside the call itself: what of the tab's place the session does
/// not know.
const PLACE: &str = "place";
const MANAGE: &str = "manage";
/// The variants that only hold another enum.
const OUTER: [&str; 3] = ["own", "act", MANAGE];

impl Verb {
    /// The subject of its method.
    pub fn subject(&self) -> &'static str {
        self.method.split_once('/').map_or(self.method, |(subject, _)| subject)
    }

    /// The method called `name`, whose call the server reads.
    pub fn named(name: &str) -> Option<&'static Verb> {
        VERBS.iter().find(|verb| verb.method == name)
    }

    /// The method `call` goes by, with the objects its params are made of.
    fn of(kind: Kind, call: &Content) -> Json<(&'static Verb, Vec<Box<RawValue>>)> {
        let mut path = String::new();
        let mut params = Vec::new();
        let (mut name, mut carried) = variant(call.text())?;
        loop {
            path.push_str(&name);
            let Some(inner) = carried.take() else { break };
            if !OUTER.contains(&name.as_str()) {
                params.push(inner);
                break;
            }
            let inner = if name == MANAGE {
                let mut fields = object(inner.get())?;
                params.extend(fields.remove(PLACE));
                (fields.remove("call")).ok_or_else(|| serde_json::Error::missing_field("call"))?
            } else {
                inner
            };
            path.push('.');
            (name, carried) = variant(inner.get())?;
        }
        (VERBS.iter())
            .find(|verb| verb.kind == kind && verb.call == path)
            .map(|verb| (verb, params))
            .ok_or_else(|| serde_json::Error::custom(format!("`{path}` has no method")))
    }

    /// The call `params` make, as its enum reads it; the enum passes over the session and the id among them.
    fn nested(&self, params: &str) -> Json<Content> {
        let mut variants = self.call.rsplit('.');
        let last = variants.next().unwrap_or_default();
        let mut call = match self.alone {
            true => format!(r#""{last}""#),
            false => wrapped(last, params),
        };
        for outer in variants {
            call = match outer {
                MANAGE => wrapped(MANAGE, &format!(r#"{{"{PLACE}":{params},"call":{call}}}"#)),
                outer => wrapped(outer, &call),
            };
        }
        Content::from_text(call)
    }

    /// The call of this method with `params`.
    pub(crate) fn read(&self, params: Option<&RawValue>) -> Result<Call, Refusal> {
        #[derive(Deserialize)]
        struct Common {
            session: u64,
            #[serde(default)]
            once: Option<String>,
        }
        let params = params.map_or("{}", RawValue::get);
        let read = || {
            let Common { session: id, once } = serde_json::from_str(params)?;
            if self.told == Told::Prompt && once.as_deref().is_none_or(str::is_empty) {
                return Err(serde_json::Error::custom("a message needs a `once`"));
            }
            let call = self.nested(params)?;
            Ok(match self.kind {
                Kind::Command => Call::Session {
                    id,
                    command: call,
                    once,
                },
                Kind::Agent => Call::SessionHandle { id, call, once },
            })
        };
        read().map_err(|error: serde_json::Error| Refusal::coded(refusal::MALFORMED, error.to_string()))
    }

    /// What the variants of the reply `json` carry, where it is this method's; the refusal it is otherwise.
    fn carried(&self, json: &str) -> Json<Result<Option<Box<RawValue>>, Refusal>> {
        let mut rest: Option<Box<RawValue>> = None;
        for expected in self.reply.split('.') {
            let (name, carried) = variant(rest.as_deref().map_or(json, RawValue::get))?;
            if name != expected {
                let why = match (name.as_str(), carried) {
                    (REFUSED, Some(why)) => serde_json::from_str(why.get()).unwrap_or_default(),
                    _ => "this agent cannot do that".to_owned(),
                };
                return Ok(Err(Refusal::coded(refusal::FAILED, why)));
            }
            rest = carried;
        }
        Ok(Ok(rest))
    }

    /// The result of a method that sends a prompt, whose `json` says where it went.
    fn went(&self, json: &str) -> Json<Reply> {
        let (name, carried) = variant(json)?;
        if name == DONE {
            return Content::from_text("{}".to_owned()).map(Reply::Fields);
        }
        let Some((_, field)) = WENT.iter().find(|(reply, _)| *reply == name) else {
            return self.carried(json).map(|other| match other {
                Ok(_) => Reply::refused_as(refusal::FAILED, "this agent cannot do that"),
                Err(why) => Reply::Refused(why),
            });
        };
        let (how, carried) = variant(carried.as_deref().map_or("null", RawValue::get))?;
        let carried = carried.as_deref().map_or("null", RawValue::get);
        match how.as_str() {
            "error" | "Err" => failed(carried).map(Reply::Refused),
            _ => Content::from_text(wrapped(field, carried)).map(Reply::Fields),
        }
    }

    /// The reply of a method that sends a prompt, whose `result` says where it went.
    fn came_to(&self, result: &Content) -> Json<Reply> {
        let fields = object(result.text())?;
        let went = (WENT.iter()).find_map(|(reply, field)| {
            let told = fields.get(*field).filter(|told| told.get() != "null")?;
            Some(wrapped(reply, &wrapped("ok", told.get())))
        });
        let reply = match went {
            Some(went) => went,
            // A message that went into the turn may have no id.
            None if self.reply == "steered" => wrapped(self.reply, &wrapped("ok", "null")),
            None => format!(r#""{DONE}""#),
        };
        Content::from_text(reply).map(|reply| Reply::Answer(Some(reply)))
    }

    fn flat(&self, json: &str) -> Json<Reply> {
        if self.told == Told::Prompt {
            return self.went(json);
        }
        let carried = match self.carried(json)? {
            Ok(carried) => carried,
            Err(refusal) => return Ok(Reply::Refused(refusal)),
        };
        let mut text = carried.as_deref().map_or("null", RawValue::get);
        let how;
        if self.fallible && text != "null" {
            how = variant(text)?;
            let (name, carried) = &how;
            text = carried.as_deref().map_or("null", RawValue::get);
            if matches!(name.as_str(), "error" | "Err") {
                return Ok(Reply::Refused(failed(text)?));
            }
        }
        let result = match self.told {
            Told::Fields if text == "null" => return Ok(Reply::refused_as(refusal::GONE, "the session has ended")),
            Told::Fields => text.to_owned(),
            Told::Nothing | Told::Prompt => "{}".to_owned(),
            Told::Field(name) => wrapped(name, text),
            Told::Whether(name) => wrapped(
                name,
                if carried.is_some_and(|all| all.get() != "null") {
                    "true"
                } else {
                    "false"
                },
            ),
        };
        Content::from_text(result).map(Reply::Fields)
    }

    /// `reply`, which a session gave to this method, as the wire has it.
    #[must_use]
    pub fn told(&self, reply: Reply) -> Reply {
        match reply {
            Reply::Answer(Some(answer)) => self.flat(answer.text()).unwrap_or_else(|error| {
                ide_core::diag::report("wire: a session's answer cannot be told", &error);
                Reply::refused_as(refusal::FAILED, error.to_string())
            }),
            Reply::Answer(None) => Reply::refused_as(refusal::GONE, "the server runs no such session"),
            reply => reply,
        }
    }

    /// The reply whose variants carry `carried`.
    fn reply(&self, carried: Option<&str>) -> Json<Reply> {
        let mut variants = self.reply.rsplit('.');
        let last = variants.next().unwrap_or_default();
        let reply = carried.map_or_else(|| format!(r#""{last}""#), |carried| wrapped(last, carried));
        let reply = variants.fold(reply, |reply, outer| wrapped(outer, &reply));
        Content::from_text(reply).map(|reply| Reply::Answer(Some(reply)))
    }

    /// The reply `result` is.
    pub(crate) fn answered(&self, result: &Content) -> Json<Reply> {
        let field = |name: &str| Ok(object(result.text())?.remove(name));
        let held: Option<Box<RawValue>>;
        let carried = match self.told {
            Told::Nothing if self.fallible => "null",
            Told::Nothing => return self.reply(None),
            Told::Fields => result.text(),
            Told::Prompt => return self.came_to(result),
            // A field left out is one that is null (E488), which what it carries takes or not.
            Told::Field(name) => {
                held = field(name)?;
                held.as_deref().map_or("null", RawValue::get)
            }
            Told::Whether(name) => {
                held = field(name)?;
                let told = held.ok_or_else(|| serde_json::Error::custom(format!("missing field `{name}`")))?;
                match told.get() {
                    "true" => return self.reply(Some(r#"{"ok":null}"#)),
                    _ => return self.reply(Some("null")),
                }
            }
        };
        match self.fallible {
            true => self.reply(Some(&wrapped("ok", carried))),
            false => self.reply(Some(carried)),
        }
    }

    /// The reply the refusal `why` is: what the agent refused is its answer, every other stays a refusal.
    pub(crate) fn refused(&self, why: Refusal) -> Reply {
        if !why.is(refusal::FAILED) {
            return Reply::Refused(why);
        }
        let reply = match (self.fallible, self.kind) {
            // Without the agent's own error the refusal is the server's.
            (true, _) => match why.details.get(WHY) {
                Some(told) => self.reply(Some(&wrapped("error", &told.to_string()))),
                None => return Reply::Refused(why),
            },
            (false, Kind::Agent) => {
                let words = serde_json::to_string(&why.reason).unwrap_or_default();
                Content::from_text(wrapped(REFUSED, &words)).map(|reply| Reply::Answer(Some(reply)))
            }
            (false, Kind::Command) => return Reply::Refused(why),
        };
        reply.unwrap_or(Reply::Refused(why))
    }
}

/// The variant of a handle's reply in which its session says no.
const REFUSED: &str = "refused";

/// The refusal that carries `why`, the agent's own error, with its words where it has some.
fn failed(why: &str) -> Json<Refusal> {
    let why: serde_json::Value = serde_json::from_str(why)?;
    let words = words(&why).unwrap_or("the session did not take it").to_owned();
    Ok(Refusal::coded(refusal::FAILED, words).with(WHY, why))
}

/// The words in an error: the text itself, or that of the variant or the field `text` inside it.
fn words(why: &serde_json::Value) -> Option<&str> {
    match why {
        serde_json::Value::String(words) => Some(words),
        serde_json::Value::Object(fields) => match fields.get("text") {
            Some(text) => text.as_str(),
            None => fields.values().next().and_then(words),
        },
        _ => None,
    }
}

/// The method the call on a session goes by; `None` for every other call.
pub(crate) fn verb_of(call: &Call) -> Option<&'static Verb> {
    let verb = match call {
        Call::Session { command, .. } => Verb::of(Kind::Command, command),
        Call::SessionHandle { call, .. } => Verb::of(Kind::Agent, call),
        _ => return None,
    };
    verb.ok().map(|(verb, _)| verb)
}

/// The method and the params of `call` on the session `id` under `once`.
pub(crate) fn request(kind: Kind, (id, once): (u64, Option<&str>), call: &Content) -> Json<(&'static str, Content)> {
    let (verb, objects) = Verb::of(kind, call)?;
    let session = to_raw_value(&id)?;
    let once = once.map(to_raw_value).transpose()?;
    let mut params: Vec<(String, &RawValue)> = Vec::new();
    for object in &objects {
        let Fields(fields) = serde_json::from_str(object.get())?;
        for (name, value) in fields {
            // A call that came over the wire holds its method's params in each of its objects.
            if !params.iter().any(|(known, _)| *known == name) {
                params.push((name, value));
            }
        }
    }
    for (name, value) in [("once", once.as_deref()), ("session", Some(&*session))] {
        let Some(value) = value else { continue };
        match params.iter_mut().find(|(known, _)| known == name) {
            Some((_, carried)) => *carried = value,
            None => params.insert(0, (name.to_owned(), value)),
        }
    }
    let mut json = Vec::new();
    serde_json::Serializer::new(&mut json).collect_map(params)?;
    let json = String::from_utf8(json).map_err(serde_json::Error::custom)?;
    Ok((verb.method, Content::from_text(json)?))
}

/// The fields of an object in their order.
struct Fields<'a>(Vec<(String, &'a RawValue)>);

impl<'de> Deserialize<'de> for Fields<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct InOrder;
        impl<'de> Visitor<'de> for InOrder {
            type Value = Fields<'de>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("the fields of a call")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Fields<'de>, A::Error> {
                let mut fields = Vec::new();
                while let Some(field) = map.next_entry()? {
                    fields.push(field);
                }
                Ok(Fields(fields))
            }
        }
        deserializer.deserialize_map(InOrder)
    }
}

/// The call `method` is on a session; `None` where it is none of them.
pub(crate) fn read(method: &Method<'_>) -> Option<Result<Call, Refusal>> {
    Verb::named(&method.name).map(|verb| verb.read(method.params))
}

#[cfg(test)]
mod golden;
#[cfg(test)]
mod tests;
