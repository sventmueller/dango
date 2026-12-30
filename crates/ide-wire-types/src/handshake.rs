use std::collections::BTreeMap;

use ide_base::unknown::{Unknown, keeps_unknown};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::capability::{self, Capabilities};
use crate::{Content, Refusal, refusal};

/// The protocol this build speaks best. What a side can do goes by the names of [`crate::capability`]; the number
/// rises only when the envelope or the handshake breaks.
pub const PROTOCOL: u32 = 6;

/// The oldest protocol this build still speaks, so that a client and a server of neighbouring versions agree after an
/// update until the server restarts.
pub const OLDEST_PROTOCOL: u32 = 6;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum ClientKind {
    Mac,
    /// The server's own command line, as `ide-server status` uses it.
    Cli,
    /// The ssh bridge of a client on another machine.
    Bridge,
    /// The iPhone app, connected over the network.
    Phone,
    /// A client of a kind this build does not know, which gets what every client gets and no more.
    #[serde(skip)]
    Unknown(Unknown),
}

keeps_unknown!(ClientKind);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Protocols {
    pub oldest: u32,
    pub newest: u32,
}

/// What one side takes at most, of which the other respects what is lower than its own; what a side does not say, it
/// does not limit beyond what this build assumes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_bytes: Option<u64>,
    /// The largest piece of a message that comes in pieces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piece_bytes: Option<u64>,
    /// How long the other side may send nothing before it counts as gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silence_ms: Option<u64>,
    /// How long the ids of calls are remembered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub once_ms: Option<u64>,
    /// What a newer version limits beyond that.
    #[serde(flatten)]
    pub more: Box<Map<String, Value>>,
}

/// The client's side of the handshake.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    pub kind: ClientKind,
    /// The client's version, for the status display.
    pub version: String,
    pub protocols: Protocols,
    /// The client's clock, which the server compares with its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now_ms: Option<u64>,
    /// What the client can do, by the names of [`crate::capability`].
    #[serde(default)]
    pub capabilities: Capabilities,
    #[serde(default)]
    pub limits: Limits,
    /// What a newer version says beyond that, which changes nothing.
    #[serde(flatten)]
    pub more: Box<Map<String, Value>>,
}

impl Hello {
    /// The hello of a client of this build.
    pub fn new(kind: ClientKind, version: &str) -> Hello {
        let core = Capabilities::core();
        let capabilities = match kind {
            ClientKind::Mac => core.with(&[
                capability::EVENTS,
                capability::ORDERS,
                capability::PHONE,
                capability::WINDOW,
                capability::TOOLS,
                // Without it the server keeps automations with services from it, as an older app would lose them.
                capability::CONNECTORS,
                capability::CENTRAL,
                capability::MAC_SOURCES,
                capability::MAC_CONTROL,
            ]),
            ClientKind::Phone => core.with(&[capability::CENTRAL]),
            _ => core.with(&[capability::EVENTS]),
        };
        let (capabilities, more) = greased(capabilities);
        Hello {
            kind,
            version: version.to_string(),
            protocols: Protocols {
                oldest: OLDEST_PROTOCOL,
                newest: PROTOCOL,
            },
            now_ms: (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|since| u64::try_from(since.as_millis()).ok()),
            capabilities,
            limits: Limits::default(),
            more,
        }
    }
}

/// `capabilities` with a name, and beside them a field, that nobody knows: a debug build says both, so a peer that
/// trips over something new is noticed before there is anything new.
fn greased(capabilities: Capabilities) -> (Capabilities, Box<Map<String, Value>>) {
    if !cfg!(debug_assertions) {
        return (capabilities, Box::default());
    }
    let random = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), PROTOCOL) >> 11;
    let name = format!("grease.{random:x}");
    (
        capabilities.with(&[&name]),
        Box::new(Map::from_iter([(name, Value::from(random))])),
    )
}

/// The server's side of the handshake.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Welcome {
    /// Changes with every start of the server, so a client notices a restart behind a reconnect.
    pub instance: String,
    pub version: String,
    /// The protocol both sides use from now on.
    pub protocol: u32,
    /// What the server offers, by the names of [`crate::capability`].
    #[serde(default)]
    pub capabilities: Capabilities,
    #[serde(default)]
    pub limits: Limits,
    /// What a newer version says beyond that, which changes nothing.
    #[serde(flatten)]
    pub more: Box<Map<String, Value>>,
}

impl Welcome {
    /// The welcome of a server of this build that offers `capabilities`.
    pub fn new(instance: &str, version: &str, protocol: u32, capabilities: Capabilities) -> Welcome {
        let (capabilities, more) = greased(capabilities);
        Welcome {
            instance: instance.to_owned(),
            version: version.to_owned(),
            protocol,
            capabilities,
            limits: Limits::default(),
            more,
        }
    }
}

/// The answer to [`crate::Call::Status`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub instance: String,
    pub version: String,
    pub pid: u32,
    pub started_ms: u64,
    /// The server's clock when it answered, so a client can tell how far its own is off.
    pub now_ms: u64,
    pub clients: Vec<ClientInfo>,
    /// Tells the server's executable from another build of the same version, as `ide_server::build_stamp` gives it.
    #[serde(default)]
    pub build: String,
    /// The work a restart would end, by name: busy agents, agents in front in terminals and running orders.
    #[serde(rename = "work")]
    pub running: Vec<String>,
    /// Part of the server did not say in time what runs in it, so `running` may lack work.
    #[serde(default, rename = "unsure")]
    pub unknown: bool,
    /// What each add-on says of itself, by its name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub addons: BTreeMap<String, Content>,
}

impl Status {
    /// Whether the server said for certain that nothing runs in it that a restart would end.
    pub fn is_idle(&self) -> bool {
        !self.unknown && self.running.is_empty()
    }
}

/// What [`capability::CLOUD`] says in [`Status::addons`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudInfo {
    pub available: bool,
    /// Why iCloud is not available, in the user's words.
    pub reason: Option<String>,
    pub push_registered: bool,
    /// The pushes received since the server started.
    pub pushes: u64,
}

/// What [`capability::ORDERS`] says in [`Status::addons`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrdersInfo {
    /// Why the factory stays off, in the user's words; `None` while it runs.
    pub off: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientInfo {
    pub kind: ClientKind,
    pub version: String,
}

/// The protocol a server of this build uses with a client that says `hello`, or why there is none.
pub fn negotiate(hello: &Hello) -> Result<u32, Refusal> {
    in_common(hello.protocols)
}

/// The newest of `protocols` this build speaks too.
pub(crate) fn in_common(protocols: Protocols) -> Result<u32, Refusal> {
    let Protocols { oldest, newest } = protocols;
    let protocol = newest.min(PROTOCOL);
    if oldest > newest || protocol < oldest.max(OLDEST_PROTOCOL) {
        return Err(no_common_protocol(oldest, newest));
    }
    Ok(protocol)
}

/// Why a client that speaks the protocols from `oldest` to `newest` is refused.
pub fn no_common_protocol(oldest: u32, newest: u32) -> Refusal {
    Refusal::coded(
        refusal::NO_COMMON_PROTOCOL,
        format!("client speaks protocols {oldest}–{newest}, server {OLDEST_PROTOCOL}–{PROTOCOL}"),
    )
    .with(
        refusal::PROTOCOLS,
        serde_json::json!({ "oldest": OLDEST_PROTOCOL, "newest": PROTOCOL }),
    )
}

/// The side that has to be updated before the two can talk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Behind {
    Client,
    Server,
}

/// Which side the `refusal` of a handshake shows to be behind a client of this build; `None` where it does not say.
pub fn behind(refusal: &Refusal) -> Option<Behind> {
    let server: Protocols = refusal.detail(refusal::PROTOCOLS)?;
    if server.newest < OLDEST_PROTOCOL {
        Some(Behind::Server)
    } else {
        (server.oldest > PROTOCOL).then_some(Behind::Client)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(oldest: u32, newest: u32) -> Refusal {
        Refusal::coded(refusal::NO_COMMON_PROTOCOL, "no").with(
            refusal::PROTOCOLS,
            serde_json::json!({ "oldest": oldest, "newest": newest }),
        )
    }

    #[test]
    fn the_refusal_names_the_side_that_is_behind() {
        assert_eq!(behind(&refused(PROTOCOL + 1, PROTOCOL + 3)), Some(Behind::Client));
        assert_eq!(behind(&refused(1, OLDEST_PROTOCOL - 1)), Some(Behind::Server));
        assert_eq!(behind(&refused(OLDEST_PROTOCOL, PROTOCOL)), None);
        assert_eq!(behind(&Refusal::of(refusal::BAD_HELLO)), None);
    }

    #[test]
    fn a_server_of_this_build_says_what_it_speaks() {
        let protocols = Protocols {
            oldest: PROTOCOL + 1,
            newest: PROTOCOL + 2,
        };
        let hello = Hello {
            protocols,
            ..Hello::new(ClientKind::Mac, "9.0.0")
        };
        let why = negotiate(&hello).unwrap_err();
        let said: Protocols = why.detail(refusal::PROTOCOLS).unwrap();
        assert_eq!(
            said,
            Protocols {
                oldest: OLDEST_PROTOCOL,
                newest: PROTOCOL
            }
        );
    }
}
