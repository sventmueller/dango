//! A client of MCP servers over Streamable HTTP, for both generations of the protocol: the one of 2026-07-28, whose
//! every request stands for itself, and those from 2025-03-26 on, which begin with a handshake.

mod answer;
mod headers;
mod listing;
pub(crate) mod program;

pub use crate::recipe::Listed;
use std::io;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use ide_core::LockRepairing;
use ide_net::{Net, Reply, Request, never_sent};
use serde_json::{Value, json};

pub use answer::{Outcome, Part};
pub use headers::Challenge;
pub use listing::listed;

use crate::news::{News, Since, Trigger};

const MODERN: &str = "2026-07-28";
/// The newest version with a handshake, which a server answers with the one it speaks.
const WITH_HANDSHAKE: &str = "2025-11-25";
/// The versions with a handshake this client speaks.
const OLDER: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const META: &str = "io.modelcontextprotocol";

/// How many pages of a list of tools are read, and how many tools are kept at most.
const PAGES: usize = 20;
const MOST_TOOLS: usize = 1000;

/// Why a request came to nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// It never reached the service.
    NotSent(String),
    /// It was sent, but how it ended is not known.
    Unclear(String),
    /// The service wants a sign-in, or one anew.
    SignIn(Challenge),
    /// The sign-in does not reach as far as this takes.
    Scope(Challenge),
    /// The service said no, in its words.
    Refused(String),
    /// The user a database knows may do more on its server than read and write tables, by these roles.
    TooMighty(String),
    /// Too many requests; the service names the seconds to wait.
    Busy(Option<u64>),
    /// What came back is no answer of the protocol.
    Malformed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Era {
    Modern,
    Handshake { version: String, session: Option<String> },
}

/// A file that goes along with the arguments of an action, such as with a mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enclosed {
    pub name: String,
    pub content: Vec<u8>,
}

/// What a connection's actions are asked of.
pub(crate) trait Peer {
    /// Learns what it takes to speak with it, without asking for any action.
    fn ready(&self) -> Result<(), Failure>;
    /// Every action it has.
    fn tools(&self) -> Result<Vec<Listed>, Failure>;
    fn call(&self, tool: &Listed, arguments: &Value) -> Result<Outcome, Failure>;
    /// The same with `files` besides the arguments, which are never left out silently.
    fn call_with(&self, tool: &Listed, arguments: &Value, files: &[Enclosed]) -> Result<Outcome, Failure> {
        if files.is_empty() {
            self.call(tool, arguments)
        } else {
            Err(Failure::Refused("this action takes no files".to_owned()))
        }
    }
    /// What `tool` lists that may be new, told apart as `trigger` says; `since` is how far it was read before.
    fn news(
        &self,
        (tool, trigger): (&Listed, &Trigger),
        arguments: &Value,
        _since: Option<&Since>,
    ) -> Result<News, Failure> {
        listing::all(&self.call(tool, arguments)?, trigger)
    }
}

impl Peer for Client<'_> {
    fn ready(&self) -> Result<(), Failure> {
        self.era().map(drop)
    }

    fn tools(&self) -> Result<Vec<Listed>, Failure> {
        Client::tools(self)
    }

    fn call(&self, tool: &Listed, arguments: &Value) -> Result<Outcome, Failure> {
        Client::call(self, tool, arguments)
    }
}

/// A connection to one MCP server. What it learned of the server's generation holds until it is dropped.
pub struct Client<'a> {
    net: &'a dyn Net,
    url: String,
    /// Sent with every request, the sign-in among them.
    headers: Vec<(String, String)>,
    era: Mutex<Option<Era>>,
    next: AtomicU64,
}

impl<'a> Client<'a> {
    /// A client of the server at `url`, sending `headers` with every request there and nowhere else.
    pub fn new(net: &'a dyn Net, url: &str, headers: Vec<(String, String)>) -> Client<'a> {
        Client {
            net,
            url: url.to_owned(),
            headers,
            era: Mutex::new(None),
            next: AtomicU64::new(1),
        }
    }

    /// Every tool of the server that can be called.
    pub fn tools(&self) -> Result<Vec<Listed>, Failure> {
        all_tools(|params| self.ask("tools/list", params, Vec::new()))
    }

    /// Calls `tool` with `arguments`.
    pub fn call(&self, tool: &Listed, arguments: &Value) -> Result<Outcome, Failure> {
        let mut extra = vec![("Mcp-Name".to_owned(), headers::value(&tool.name))];
        extra.extend(headers::of_arguments(&tool.schema, arguments).unwrap_or_default());
        let params = json!({"name": tool.name, "arguments": arguments});
        answer::outcome(&self.ask("tools/call", params, extra)?)
    }

    fn ask(&self, method: &str, params: Value, extra: Vec<(String, String)>) -> Result<Value, Failure> {
        let era = self.era()?;
        match self.send(&era, method, params.clone(), &extra) {
            // The server forgot the session and, by the protocol, did nothing with the request.
            Err(Sent::NoSession) => {
                *self.known() = None;
                let era = self.era()?;
                self.send(&era, method, params, &extra).map_err(Sent::failure)
            }
            answered => answered.map_err(Sent::failure),
        }
    }

    fn known(&self) -> std::sync::MutexGuard<'_, Option<Era>> {
        self.era
            .lock_repairing("the generation of an MCP server", |era| *era = None)
    }

    /// The server's generation: a server of the present one answers `server/discover`, any other is greeted.
    fn era(&self) -> Result<Era, Failure> {
        if let Some(era) = self.known().clone() {
            return Ok(era);
        }
        let era = match self.send(&Era::Modern, "server/discover", json!({}), &[]) {
            Ok(_) => Era::Modern,
            Err(Sent::Rpc { code, .. }) if headers::is_modern(code) => Era::Modern,
            Err(Sent::Rpc { .. } | Sent::NoSession | Sent::Status { .. }) => self.greet()?,
            Err(other) => return Err(other.failure()),
        };
        *self.known() = Some(era.clone());
        Ok(era)
    }

    fn greet(&self) -> Result<Era, Failure> {
        let first = Era::Handshake {
            version: WITH_HANDSHAKE.to_owned(),
            session: None,
        };
        let body = self.body(&first, "initialize", opening(), true);
        let reply = self.post(&first, "initialize", &body, &[]).map_err(Sent::failure)?;
        let session = reply.header("mcp-session-id").map(str::to_owned);
        let result = answer::read(reply, id_of(&body)).map_err(Sent::failure)?;
        let version = agreed(&result)?;
        let era = Era::Handshake { version, session };
        let told = self.body(&era, "notifications/initialized", json!({}), false);
        let reply = self
            .post(&era, "notifications/initialized", &told, &[])
            .map_err(Sent::failure)?;
        if reply.status >= 400 {
            return Err(answer::status(&reply).failure());
        }
        Ok(era)
    }

    fn send(&self, era: &Era, method: &str, params: Value, extra: &[(String, String)]) -> Result<Value, Sent> {
        let body = self.body(era, method, params, true);
        let reply = self.post(era, method, &body, extra)?;
        let in_session = matches!(era, Era::Handshake { session: Some(_), .. });
        if reply.status == 404 && in_session {
            return Err(Sent::NoSession);
        }
        answer::read(reply, id_of(&body))
    }

    fn body(&self, era: &Era, method: &str, params: Value, asks: bool) -> Value {
        let id = asks.then(|| self.next.fetch_add(1, Ordering::Relaxed));
        message(era, method, params, id)
    }

    fn post(&self, era: &Era, method: &str, body: &Value, extra: &[(String, String)]) -> Result<Reply, Sent> {
        let mut headers = self.headers.clone();
        let mut add = |name: &str, value: &str| headers.push((name.to_owned(), value.to_owned()));
        add("Content-Type", "application/json");
        add("Accept", "application/json, text/event-stream");
        match era {
            Era::Modern => {
                add("MCP-Protocol-Version", MODERN);
                add("Mcp-Method", method);
                headers.extend_from_slice(extra);
            }
            Era::Handshake { version, session } => {
                if method != "initialize" {
                    add("MCP-Protocol-Version", version);
                }
                if let Some(session) = session {
                    add("Mcp-Session-Id", session);
                }
            }
        }
        let body = body.to_string();
        let request = Request {
            method: "POST",
            url: &self.url,
            headers: &headers,
            body: body.as_bytes(),
        };
        self.net.once(&request).map_err(|error| Sent::broken(&error))
    }
}

/// A request as `era` writes it, or a notification without an `id`.
fn message(era: &Era, method: &str, mut params: Value, id: Option<u64>) -> Value {
    if let (Era::Modern, Some(params)) = (era, params.as_object_mut()) {
        let meta = json!({
            format!("{META}/protocolVersion"): MODERN,
            format!("{META}/clientInfo"): info(),
            format!("{META}/clientCapabilities"): {},
        });
        params.insert("_meta".to_owned(), meta);
    }
    let mut message = json!({"jsonrpc": "2.0", "method": method, "params": params});
    if let (Some(id), Some(message)) = (id, message.as_object_mut()) {
        message.insert("id".to_owned(), id.into());
    }
    message
}

/// What opens a conversation with a server of an older generation.
fn opening() -> Value {
    json!({"protocolVersion": WITH_HANDSHAKE, "capabilities": {}, "clientInfo": info()})
}

/// The version a server answered [`opening`] with.
fn agreed(result: &Value) -> Result<String, Failure> {
    let version = (result.get("protocolVersion").and_then(Value::as_str)).unwrap_or_default();
    if OLDER.contains(&version) {
        return Ok(version.to_owned());
    }
    let why = format!("the server speaks MCP {version}, which is not supported");
    Err(Failure::Refused(why))
}

/// How one request ended, before it is known what that means for the caller.
#[derive(Debug)]
enum Sent {
    NoSession,
    Rpc { code: i64, message: String },
    Status { status: u16, said: String },
    Other(Failure),
}

impl Sent {
    fn broken(error: &io::Error) -> Sent {
        Sent::Other(if never_sent(error) {
            Failure::NotSent(error.to_string())
        } else {
            Failure::Unclear(error.to_string())
        })
    }

    fn failure(self) -> Failure {
        match self {
            Sent::NoSession => Failure::Refused("the server forgot the session twice".into()),
            Sent::Rpc { message, .. } => Failure::Refused(message),
            // A server that failed may have done its work before.
            Sent::Status { status, said } if status >= 500 => Failure::Unclear(format!("HTTP {status} {said}")),
            Sent::Status { status, said } => Failure::Refused(format!("HTTP {status} {said}")),
            Sent::Other(failure) => failure,
        }
    }
}

/// The tools of every page that `ask` brings.
fn all_tools(ask: impl Fn(Value) -> Result<Value, Failure>) -> Result<Vec<Listed>, Failure> {
    let mut tools = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..PAGES {
        let params = cursor.as_ref().map_or_else(|| json!({}), |at| json!({"cursor": at}));
        let page = ask(params)?;
        let listed = (page.get("tools").and_then(Value::as_array))
            .ok_or_else(|| Failure::Malformed("the list of tools is missing".into()))?;
        tools.extend(listed.iter().filter_map(read_tool));
        cursor = (page.get("nextCursor").and_then(Value::as_str)).map(str::to_owned);
        if cursor.is_none() || tools.len() >= MOST_TOOLS {
            break;
        }
    }
    tools.truncate(MOST_TOOLS);
    Ok(tools)
}

fn id_of(body: &Value) -> &Value {
    body.get("id").unwrap_or(&Value::Null)
}

fn info() -> Value {
    json!({"name": ide_product::NAME, "version": ide_product::VERSION})
}

/// A listed tool; none for one that breaks the rules on the headers its arguments go into, which the protocol has the
/// client leave out.
fn read_tool(tool: &Value) -> Option<Listed> {
    let text = |name: &str| tool.get(name).and_then(Value::as_str).map(str::to_owned);
    let schema = (tool.get("inputSchema").cloned()).unwrap_or_else(|| json!({"type": "object"}));
    headers::of_arguments(&schema, &Value::Null)?;
    Some(Listed {
        name: text("name").filter(|name| !name.is_empty())?,
        title: text("title"),
        description: text("description").unwrap_or_default(),
        schema,
        says_it_reads: tool.pointer("/annotations/readOnlyHint") == Some(&Value::Bool(true)),
    })
}

#[cfg(test)]
mod tests;
