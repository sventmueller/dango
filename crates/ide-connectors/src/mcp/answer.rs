//! Reading what a server answers: one JSON message, or a stream of events that ends with it.

use std::io::{BufRead, BufReader, Read};

use ide_core::diag::report;
use ide_net::Reply;
use serde_json::Value;

use super::headers::Challenge;
use super::{Failure, Sent};

/// The most of an answer that is read.
const MOST: u64 = 16 * 1024 * 1024;
/// The most of an error's text that is kept.
const SAID: usize = 500;

/// What a call came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub parts: Vec<Part>,
    /// Whether the service says that the action failed.
    pub failed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Text(String),
    Picture { media_type: String, base64: String },
}

/// The result of the request `id` in `reply`.
pub(super) fn read(reply: Reply, id: &Value) -> Result<Value, Sent> {
    let kind = reply.header("content-type").unwrap_or_default().to_ascii_lowercase();
    if !(200..300).contains(&reply.status) {
        return Err(refused(reply, id));
    }
    let message = if kind.starts_with("text/event-stream") {
        event(reply.body, id)?
    } else {
        let mut bytes = Vec::new();
        (reply.body.take(MOST).read_to_end(&mut bytes)).map_err(|error| lost(&error))?;
        let message = serde_json::from_slice(&bytes).map_err(|error| malformed(&error.to_string()))?;
        if !answers(&message, id) {
            return Err(malformed("the answer belongs to another request"));
        }
        message
    };
    result(message)
}

/// Whether `message` answers the request `id`. An error may leave the id out, as of a request nobody could read.
fn answers(message: &Value, id: &Value) -> bool {
    let told = message.get("id").filter(|told| !told.is_null());
    told.map_or_else(|| message.get("error").is_some(), |told| told == id)
}

fn lost(error: &std::io::Error) -> Sent {
    Sent::Other(Failure::Unclear(error.to_string()))
}

fn malformed(why: &str) -> Sent {
    Sent::Other(Failure::Malformed(why.to_owned()))
}

pub(super) fn result(mut message: Value) -> Result<Value, Sent> {
    if let Some(error) = message.get("error") {
        return Err(rpc(error));
    }
    (message.get_mut("result").map(Value::take)).ok_or_else(|| malformed("the answer has no result"))
}

fn rpc(error: &Value) -> Sent {
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("no reason given");
    Sent::Rpc {
        code: error.get("code").and_then(Value::as_i64).unwrap_or_default(),
        message: message.chars().take(SAID).collect(),
    }
}

/// The message that answers `id` in a stream of server-sent events; what else comes there is passed over.
fn event(body: Box<dyn Read + Send>, id: &Value) -> Result<Value, Sent> {
    let mut lines = BufReader::new(body.take(MOST));
    let (mut line, mut data) = (Vec::new(), String::new());
    loop {
        line.clear();
        let read = lines.read_until(b'\n', &mut line).map_err(|error| lost(&error))?;
        let text = String::from_utf8_lossy(&line);
        let text = text.trim_end_matches(['\n', '\r']);
        if let Some(more) = text.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(more.strip_prefix(' ').unwrap_or(more));
        }
        if (text.is_empty() || read == 0) && !data.is_empty() {
            let message = serde_json::from_str::<Value>(&data)
                .inspect_err(|error| report("reading an event of an MCP service", error))
                .ok();
            let answers = |message: &Value| message.get("id") == Some(id) && message.get("method").is_none();
            if let Some(message) = message.filter(answers) {
                return Ok(message);
            }
            data.clear();
        }
        if read == 0 {
            return Err(Sent::Other(Failure::Unclear(
                "the stream ended before the answer".into(),
            )));
        }
    }
}

/// Why `reply`, whose status is no success, came to nothing.
fn refused(mut reply: Reply, id: &Value) -> Sent {
    if let sent @ Sent::Other(_) = status(&reply) {
        return sent;
    }
    let mut bytes = Vec::new();
    // What a broken error body says is not worth more than its status.
    let _ = (&mut reply.body).take(64 * 1024).read_to_end(&mut bytes);
    let is_json = (reply.header("content-type")).is_some_and(|kind| kind.contains("json"));
    let message = serde_json::from_slice::<Value>(&bytes)
        .inspect_err(|error| {
            if is_json {
                report("reading why an MCP service refused", error);
            }
        })
        .ok();
    let own = |message: &Value| (message.get("id")).is_none_or(|told| told == id || told.is_null());
    if let Some(error) = (message.as_ref().filter(|message| own(message))).and_then(|message| message.get("error"))
        && error.get("code").is_some()
    {
        return rpc(error);
    }
    let said = String::from_utf8_lossy(&bytes).trim().chars().take(SAID).collect();
    Sent::Status {
        status: reply.status,
        said,
    }
}

/// What the status and headers of `reply` say by themselves.
pub(super) fn status(reply: &Reply) -> Sent {
    let challenge = || Challenge::read(reply.header("www-authenticate").unwrap_or_default());
    match reply.status {
        401 => Sent::Other(Failure::SignIn(challenge())),
        403 if challenge().error.as_deref() == Some("insufficient_scope") => Sent::Other(Failure::Scope(challenge())),
        429 => {
            let wait = reply.header("retry-after").and_then(|wait| wait.trim().parse().ok());
            Sent::Other(Failure::Busy(wait))
        }
        300..=399 => {
            let why = "the service moved; its new address has to be connected anew";
            Sent::Other(Failure::Refused(why.into()))
        }
        status => Sent::Status {
            status,
            said: String::new(),
        },
    }
}

/// What the result of a call holds.
pub(super) fn outcome(result: &Value) -> Result<Outcome, Failure> {
    if result.get("resultType").and_then(Value::as_str) == Some("input_required") {
        let why = "the service asks for more input before it goes on, which connectors cannot give";
        return Err(Failure::Refused(why.into()));
    }
    let content = result.get("content").and_then(Value::as_array);
    let mut parts: Vec<Part> = content.into_iter().flatten().filter_map(part).collect();
    let has_text = parts.iter().any(|part| matches!(part, Part::Text(_)));
    if let Some(structured) = result.get("structuredContent").filter(|_| !has_text) {
        parts.push(Part::Text(structured.to_string()));
    }
    Ok(Outcome {
        parts,
        failed: result.get("isError") == Some(&Value::Bool(true)),
    })
}

fn part(content: &Value) -> Option<Part> {
    let text = |path: &str| content.pointer(path).and_then(Value::as_str).map(str::to_owned);
    match content.get("type").and_then(Value::as_str)? {
        "text" => text("/text").map(Part::Text),
        "image" => Some(Part::Picture {
            media_type: text("/mimeType")?,
            base64: text("/data")?,
        }),
        "resource_link" => Some(Part::Text(format!(
            "{} {}",
            text("/name").unwrap_or_default(),
            text("/uri")?
        ))),
        "resource" => text("/resource/text").or_else(|| text("/resource/uri")).map(Part::Text),
        other => Some(Part::Text(format!("[{other} left out]"))),
    }
}
