use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::capability::{DEVICES, NETWORK, SESSIONS, TABS, TERMINALS, WORKSPACES};
use crate::method::Method;
use crate::session::{Asked, Kind, Verb};
use crate::{Content, Frames, Hello, Refusal, Reply, TerminalSpec};

/// What one side asks of the other, as the `method` and the `params` of a request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum Call {
    /// The first call of every connection; nothing else is answered before it.
    #[serde(rename = "connection/hello")]
    Hello(Hello),
    /// The client's sign of life; answered with [`Reply::Pong`].
    #[serde(rename = "connection/ping")]
    Ping,
    /// What became of a call sent before under a client's id, without the call itself: answered as the call is when it
    /// comes again, or refused as [`crate::refusal::UNHEARD`] where the server does not know the id, so the client
    /// sends the call.
    #[serde(rename = "connection/after")]
    After(Earlier),

    /// How the server is doing; answered with [`Reply::Status`].
    #[serde(rename = "server/status")]
    Status,
    /// Ends the server once its running work is stopped.
    #[serde(rename = "server/shutdown")]
    Shutdown,
    /// Ends the server and starts it again, as an update needs. With `if_idle` it is refused as
    /// [`crate::refusal::IN_USE`] if anything runs in the server as it takes the call (E450).
    #[serde(rename = "server/restart")]
    Restart {
        #[serde(default)]
        if_idle: bool,
    },

    /// Answered with [`Reply::Terminals`].
    #[serde(rename = "terminal/list")]
    Terminals,
    /// Starts a terminal; answered with [`Reply::Terminal`]. A repeat under the same `once` starts no second terminal, as
    /// with [`Call::StartSession`].
    #[serde(rename = "terminal/open")]
    OpenTerminal { spec: TerminalSpec, once: String },
    /// As the first call of a connection, in place of the hello, turns it into the terminal's byte stream once it is
    /// answered: what the client writes is typed into the terminal, what the terminal writes comes back, starting with
    /// what it showed recently.
    #[serde(rename = "terminal/attach")]
    Attach {
        #[serde(rename = "terminal")]
        id: u64,
        columns: u16,
        rows: u16,
        /// Asks for the stream of [`crate::frames`] in place of the plain bytes, where the server names
        /// [`crate::capability::FRAMES`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        frames: Option<Frames>,
    },
    #[serde(rename = "terminal/resize")]
    Resize {
        #[serde(rename = "terminal")]
        id: u64,
        columns: u16,
        rows: u16,
    },
    /// Ends the terminal's program.
    #[serde(rename = "terminal/close")]
    CloseTerminal {
        #[serde(rename = "terminal")]
        id: u64,
    },

    /// Every session the server runs, the released ones included, with the agent's id of each; answered with
    /// [`Reply::SessionList`].
    #[serde(rename = "session/list")]
    SessionList,
    /// Starts an agent session from an `ide_session::PortableLaunch`; answered with [`Reply::Started`] or refused as
    /// [`crate::refusal::NOT_STARTED`]. `once` is the client's id of the call, made before the first try: a repeat
    /// starts no second session but gets the first one's answer (E428).
    #[serde(rename = "session/start")]
    StartSession { launch: Content, once: String },
    /// Runs an `ide_session::Command` on the session, on the wire a method of its own ([`crate::session`]); answered with
    /// [`Reply::Answer`] carrying its reply. Under the client's id `once`, which every command that changes something
    /// carries, the server runs it at most once and keeps it with its answer over a restart (E424): a repeat gets the
    /// recorded answer, or a refusal as [`crate::refusal::UNCLEAR`] when it was running as the server stopped.
    #[serde(skip)]
    Session {
        id: u64,
        command: Content,
        once: Option<String>,
    },
    /// Runs an `ide_session::HandleCall` on the session's agent, as [`Call::Session`] does.
    #[serde(skip)]
    SessionHandle {
        id: u64,
        call: Content,
        once: Option<String>,
    },
    /// Ends the session and lets it go.
    #[serde(rename = "session/end")]
    EndSession {
        #[serde(rename = "session")]
        id: u64,
    },

    /// The tabs of the workspace `workspace`, of every workspace of the list when `None`; answered with
    /// [`Reply::Tabs`] (docs/phase-30.md, E436).
    #[serde(rename = "tab/list")]
    Tabs {
        #[serde(default)]
        workspace: Option<String>,
    },
    /// Opens a tab and starts what it runs, once per id (E437); answered with [`Reply::Tab`]. In an untrusted folder the
    /// tab is opened and nothing starts (E22).
    #[serde(rename = "tab/open")]
    OpenTab(crate::NewTab),
    /// Starts the session or terminal of tab `tab` where none runs, as after a restart of the server or once its folder
    /// is trusted: an agent resumes its conversation. A client may give the launch, the tab's own is taken otherwise;
    /// answered like [`Call::OpenTab`].
    #[serde(rename = "tab/start")]
    StartTab {
        once: String,
        tab: String,
        #[serde(default)]
        launch: Option<Content>,
    },
    /// Closes the tab on every device and ends its session or terminal (E438); a tab that is gone already counts as
    /// closed.
    #[serde(rename = "tab/close")]
    CloseTab { tab: String },
    /// Refused as [`crate::refusal::OUTDATED`] when the workspace's tabs moved past `revision`, the one the client saw.
    #[serde(rename = "tab/rename")]
    RenameTab { tab: String, title: String, revision: u64 },
    /// Puts the tab at place `to` among its workspace's tabs; refused like [`Call::RenameTab`].
    #[serde(rename = "tab/move")]
    MoveTab { tab: String, to: usize, revision: u64 },
    /// Puts a tab a client opened without the server on the list, or finds the one it has (R162); answered with
    /// [`Reply::Tab`].
    #[serde(rename = "tab/register")]
    RegisterTab(crate::KnownTab),

    /// The workspaces the server owns; answered with [`Reply::Workspaces`].
    #[serde(rename = "workspace/list")]
    Workspaces,
    /// Makes a workspace, or finds the one of the same folder; answered with [`Reply::Workspace`].
    #[serde(rename = "workspace/create")]
    CreateWorkspace(crate::NewWorkspace),
    /// Takes the workspace off the list, never its folder (E381). While work runs in it and `stop` is false, refused
    /// as [`crate::refusal::IN_USE`]; with `stop` the work ends first.
    #[serde(rename = "workspace/remove")]
    RemoveWorkspace {
        #[serde(rename = "workspace")]
        id: String,
        #[serde(default)]
        stop: bool,
    },
    /// Refused as [`crate::refusal::OUTDATED`] when the list moved past `revision`, the one the client saw.
    #[serde(rename = "workspace/rename")]
    RenameWorkspace {
        #[serde(rename = "workspace")]
        id: String,
        name: String,
        revision: u64,
    },
    /// Puts the workspace at place `to` of the list; refused like [`Call::RenameWorkspace`].
    #[serde(rename = "workspace/move")]
    MoveWorkspace {
        #[serde(rename = "workspace")]
        id: String,
        to: usize,
        revision: u64,
    },
    /// Trusts the workspace's folder or takes the trust back (E22, E382), as the client asked the user.
    #[serde(rename = "workspace/trust")]
    TrustWorkspace {
        #[serde(rename = "workspace")]
        id: String,
        trusted: bool,
    },
    /// The folders inside `folder`, the home folder when `None`, never outside it; answered with [`Reply::Folders`].
    #[serde(rename = "workspace/folders")]
    BrowseFolders {
        #[serde(default)]
        folder: Option<std::path::PathBuf>,
    },

    /// The devices paired over the network; answered with [`Reply::Devices`].
    #[serde(rename = "device/list")]
    Devices,
    /// Opens a pairing code for a device that pairs over the network; answered with [`Reply::PairingCode`].
    #[serde(rename = "device/code")]
    PairingCode,
    /// Pairs a device by the `public` key it made itself: the calling client, which reached the server through the local
    /// socket or the ssh bridge and is trusted by that, or an iPhone it speaks for; a key that is registered already
    /// stays with its device. Answered with [`Reply::Enrolled`], or refused as [`crate::refusal::REVOKED`].
    #[serde(rename = "device/enroll")]
    EnrollDevice {
        name: String,
        public: String,
        kind: crate::DeviceKind,
        /// The lapsed devices whose place it takes.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        replaces: Vec<String>,
        /// Without it any revocation the server remembers of the device counts.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        allowed: Option<crate::Allowance>,
    },
    /// Forgets a paired device, which can no longer connect.
    #[serde(rename = "device/revoke")]
    RevokeDevice {
        #[serde(rename = "device")]
        id: String,
    },

    /// The network listener's state; answered with [`Reply::Network`].
    #[serde(rename = "network/status")]
    Network,
    /// Changes the listener's settings; answered with [`Reply::Network`].
    #[serde(rename = "network/set")]
    SetNetwork(crate::NetworkSettings),

    /// A call to the add-on `addon` ([`crate::capability::ORDERS`] and the others), which alone knows what `call` is:
    /// an enum tagged by `method` with its `params`, whose method follows the add-on's name on the wire. Answered with
    /// [`Reply::Answer`], or refused as [`crate::refusal::UNKNOWN`].
    #[serde(skip)]
    Addon { addon: String, call: Content },
    /// A call this build does not know, by its name; answered as [`crate::refusal::UNKNOWN`].
    #[serde(skip)]
    Unknown(String),
}

/// Whether a call may come over the server's network listener, where paired devices connect (E293, E321).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// Over the local socket, the ssh bridge and the network alike.
    Anywhere,
    /// Only over the local socket and the ssh bridge; a paired device that makes it is refused, the call named by these
    /// words, so it can neither pair others nor outlive its own revocation.
    Local(&'static str),
}

/// How the result of a call reads, kept while the call waits for it, as a result does not say itself what it is.
#[derive(Clone, Copy)]
pub struct Expected(Form);

#[derive(Clone, Copy)]
enum Form {
    Read(fn(&Content) -> serde_json::Result<Reply>),
    /// As the method on a session says.
    Session(&'static Verb),
}

impl Expected {
    /// The reply `result` holds.
    pub fn read(self, result: &Content) -> serde_json::Result<Reply> {
        match self.0 {
            Form::Read(read) => read(result),
            Form::Session(verb) => verb.answered(result),
        }
    }

    /// The reply the refusal `why` is.
    pub(crate) fn refused(self, why: Refusal) -> Reply {
        match self.0 {
            Form::Read(_) => Reply::Refused(why),
            Form::Session(verb) => verb.refused(why),
        }
    }
}

fn terminal(result: &Content) -> serde_json::Result<Reply> {
    result.read().map(Reply::Terminal)
}

fn started(result: &Content) -> serde_json::Result<Reply> {
    field(result, "session").map(|session| Reply::Started { session })
}

fn answer(result: &Content) -> serde_json::Result<Reply> {
    let mut fields: std::collections::HashMap<String, Content> = result.read()?;
    Ok(Reply::Answer(fields.remove("answer")))
}

/// The field `name` of the object `result`.
fn field<T: DeserializeOwned>(result: &Content, name: &str) -> serde_json::Result<T> {
    let mut fields: std::collections::HashMap<String, Content> = result.read()?;
    match fields.remove(name) {
        Some(field) => field.read(),
        None => Err(serde::de::Error::custom(format!("missing field `{name}`"))),
    }
}

impl Call {
    /// A call of the add-on `addon`, where `call` is an enum tagged by `method` with its `params`.
    pub fn addon(addon: &str, call: &impl Serialize) -> serde_json::Result<Call> {
        let addon = addon.to_owned();
        Content::of(call).map(|call| Call::Addon { addon, call })
    }

    /// The method on a session the call is, if it is one.
    pub fn verb(&self) -> Option<&'static Verb> {
        let verb = match self {
            Call::Session { command, .. } => Verb::of(Kind::Command, command),
            Call::SessionHandle { call, .. } => Verb::of(Kind::Agent, call),
            _ => return None,
        };
        verb.ok().map(|(verb, _)| verb)
    }

    /// The call `method` is on a session; `None` where it is none of them.
    pub(crate) fn on_session(method: &Method<'_>) -> Option<Result<Call, Refusal>> {
        let verb = Verb::named(&method.name)?;
        Some(
            verb.read(method.params)
                .map(|Asked { id, call, once }| match verb.kind {
                    Kind::Command => Call::Session {
                        id,
                        command: call,
                        once,
                    },
                    Kind::Agent => Call::SessionHandle { id, call, once },
                }),
        )
    }

    /// What [`Call::After`] asks with for this call; `None` for one that carries no `once`.
    pub fn earlier(&self) -> Option<Earlier> {
        let (method, once) = match self {
            Call::OpenTerminal { once, .. } => ("terminal/open".to_owned(), once.clone()),
            Call::StartSession { once, .. } => ("session/start".to_owned(), once.clone()),
            Call::Session { once, .. } | Call::SessionHandle { once, .. } => {
                (self.verb()?.method.to_owned(), once.clone()?)
            }
            Call::OpenTab(tab) => ("tab/open".to_owned(), tab.once.clone()),
            Call::StartTab { once, .. } => ("tab/start".to_owned(), once.clone()),
            Call::Addon { addon, call } => (format!("{addon}/{}", call.method()?), call.once()?),
            _ => return None,
        };
        Some(Earlier { method, once })
    }

    /// How its result reads.
    pub fn expects(&self) -> Expected {
        Expected(Form::Read(match self {
            Call::Session { .. } | Call::SessionHandle { .. } => {
                return Expected(self.verb().map_or(Form::Read(answer), Form::Session));
            }
            Call::Hello(_) => |result| result.read().map(Reply::Welcome),
            Call::Ping => |result| field(result, "instance").map(|instance| Reply::Pong { instance }),
            Call::Status => |result| result.read().map(Reply::Status),
            Call::After(earlier) => return earlier.expects(),
            Call::OpenTerminal { .. } => terminal,
            Call::Terminals => |result| result.read().map(Reply::Terminals),
            Call::Attach { .. } => |result| field(result, "protocol").map(|protocol| Reply::Attached { protocol }),
            Call::StartSession { .. } => started,
            Call::Addon { .. } => answer,
            Call::SessionList => |result| result.read().map(Reply::SessionList),
            Call::Tabs { .. } => |result| field(result, "workspaces").map(Reply::Tabs),
            Call::OpenTab(_) | Call::StartTab { .. } | Call::RegisterTab(_) => |result| result.read().map(Reply::Tab),
            Call::Workspaces => |result| result.read().map(Reply::Workspaces),
            Call::CreateWorkspace(_) => |result| result.read().map(Reply::Workspace),
            Call::BrowseFolders { .. } => |result| result.read().map(Reply::Folders),
            Call::PairingCode => |result| result.read().map(Reply::PairingCode),
            Call::EnrollDevice { .. } => |result| result.read().map(Reply::Enrolled),
            Call::Devices => |result| result.read().map(Reply::Devices),
            Call::Network | Call::SetNetwork(_) => |result| result.read().map(Reply::Network),
            Call::Shutdown
            | Call::Restart { .. }
            | Call::Resize { .. }
            | Call::CloseTerminal { .. }
            | Call::EndSession { .. }
            | Call::CloseTab { .. }
            | Call::RenameTab { .. }
            | Call::MoveTab { .. }
            | Call::RemoveWorkspace { .. }
            | Call::RenameWorkspace { .. }
            | Call::MoveWorkspace { .. }
            | Call::TrustWorkspace { .. }
            | Call::RevokeDevice { .. }
            | Call::Unknown(_) => |_| Ok(Reply::Done),
        }))
    }

    /// Where the call may come from; every variant states it, so a new one does not compile without a decision.
    pub fn reach(&self) -> Reach {
        match self {
            Call::Hello(_)
            | Call::Ping
            | Call::After(_)
            | Call::Status
            | Call::Shutdown
            | Call::Restart { .. }
            | Call::Terminals
            | Call::OpenTerminal { .. }
            // As the first call of a connection of its own the server attaches it before it screens network calls.
            | Call::Attach { .. }
            | Call::Resize { .. }
            | Call::CloseTerminal { .. }
            | Call::SessionList
            | Call::StartSession { .. }
            | Call::Session { .. }
            | Call::SessionHandle { .. }
            | Call::EndSession { .. }
            | Call::Tabs { .. }
            | Call::OpenTab(_)
            | Call::StartTab { .. }
            | Call::CloseTab { .. }
            | Call::RenameTab { .. }
            | Call::MoveTab { .. }
            | Call::RegisterTab(_)
            | Call::Workspaces
            | Call::CreateWorkspace(_)
            | Call::RemoveWorkspace { .. }
            | Call::RenameWorkspace { .. }
            | Call::MoveWorkspace { .. }
            | Call::TrustWorkspace { .. }
            | Call::BrowseFolders { .. }
            | Call::Addon { .. }
            // Refused wherever it comes from, so it needs no screening.
            | Call::Unknown(_) => Reach::Anywhere,
            Call::PairingCode | Call::EnrollDevice { .. } => Reach::Local("pairing"),
            Call::Devices => Reach::Local("the list of devices"),
            Call::RevokeDevice { .. } => Reach::Local("revoking a device"),
            Call::Network | Call::SetNetwork(_) => Reach::Local("the network settings"),
        }
    }

    /// What the other side must be able to do to take the call, which is the subject it belongs to; `None` for what
    /// every server takes.
    pub fn needs(&self) -> Option<&str> {
        Some(match self {
            Call::Hello(_)
            | Call::Ping
            | Call::After(_)
            | Call::Status
            | Call::Shutdown
            | Call::Restart { .. }
            | Call::Unknown(_) => return None,
            Call::Terminals
            | Call::OpenTerminal { .. }
            | Call::Attach { .. }
            | Call::Resize { .. }
            | Call::CloseTerminal { .. } => TERMINALS,
            Call::Session { .. } | Call::SessionHandle { .. } => {
                self.verb().map_or(SESSIONS, |verb| needs_of(LATER, verb))
            }
            Call::SessionList | Call::StartSession { .. } | Call::EndSession { .. } => SESSIONS,
            Call::Tabs { .. }
            | Call::OpenTab(_)
            | Call::StartTab { .. }
            | Call::CloseTab { .. }
            | Call::RenameTab { .. }
            | Call::MoveTab { .. }
            | Call::RegisterTab(_) => TABS,
            Call::Workspaces
            | Call::CreateWorkspace(_)
            | Call::RemoveWorkspace { .. }
            | Call::RenameWorkspace { .. }
            | Call::MoveWorkspace { .. }
            | Call::TrustWorkspace { .. }
            | Call::BrowseFolders { .. } => WORKSPACES,
            Call::Devices | Call::PairingCode | Call::EnrollDevice { .. } | Call::RevokeDevice { .. } => DEVICES,
            Call::Network | Call::SetNetwork(_) => NETWORK,
            Call::Addon { addon, .. } => addon,
        })
    }
}

/// The methods on a session that came after protocol 6 was released, each with the name of what a server must be able to
/// do to take it: the method fails alone where the server lacks that (E486).
const LATER: &[(&str, &str)] = &[];

/// What a server must be able to do to take `verb`, where `later` lists what came later.
fn needs_of(later: &[(&str, &'static str)], verb: &Verb) -> &'static str {
    let needed = later.iter().find(|(method, _)| *method == verb.method);
    needed.map_or(verb.subject(), |(_, needed)| needed)
}

/// The call [`Call::After`] asks for: its method and the client's id it was sent under.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Earlier {
    pub method: String,
    pub once: String,
}

impl Earlier {
    /// As [`Call::expects`] says of the call itself; a method this build does not know is refused before it is read.
    fn expects(&self) -> Expected {
        if let Some(verb) = Verb::named(&self.method) {
            return Expected(Form::Session(verb));
        }
        Expected(Form::Read(match self.method.as_str() {
            "session/start" => started,
            "terminal/open" => terminal,
            "tab/open" | "tab/start" => |result| result.read().map(Reply::Tab),
            _ => answer,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capability::AGENT;

    #[test]
    fn a_method_that_came_later_needs_its_own_name_and_every_other_one_that_of_its_subject() {
        let later = [("session/steer", "session.steer")];
        let needs = |method| needs_of(&later, Verb::named(method).unwrap());
        assert_eq!(needs("session/steer"), "session.steer");
        assert_eq!(needs("session/send"), SESSIONS);
        assert_eq!(needs("agent/account"), AGENT);
    }
}
