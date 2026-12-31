//! What a client asks the add-on `connectors` of a server (`ide_wire::capability::CONNECTORS`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::news::Trigger;
use crate::recipe::{Class, Cost, SignIn, Topic, Wording};
use crate::rights::{Role, Setting};

/// Why a change was not made, in the user's words.
pub type Why = String;

/// What a client asks of a server's connectors. Each answers a [`List`], but [`Call::Connect`], [`Call::Again`]
/// and [`Call::Returned`] a [`Step`], [`Call::Look`] a [`Connected`] and those about a thread its [`crate::rights::Marks`],
/// and those about models [`Models`].
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Call {
    List {},
    /// Begins to connect a service.
    Connect {
        service: Service,
        name: String,
        /// The projects it is for; none for every one the user trusts.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        projects: Option<Vec<PathBuf>>,
        /// What the user typed, for a service that takes a key.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<Key>,
        /// The app the user registered there, for a service that takes only those it knows.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client: Option<OwnClient>,
        /// The variables of a program, whose values may be secrets.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        variables: BTreeMap<String, String>,
        /// That the user agreed to what [`Step::Confirm`] says.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        confirmed: bool,
    },
    /// Signs in anew at a connected service.
    Again {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<Key>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client: Option<OwnClient>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        confirmed: bool,
    },
    /// What the browser brought back to the client from the sign-in with this `state`.
    Returned {
        state: String,
        code: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        issuer: Option<String>,
    },
    /// The user gave the sign-in up.
    GiveUp {
        state: String,
    },
    /// One connection with its actions, permits and last uses.
    Look {
        id: String,
    },
    Change {
        id: String,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        projects: Option<Vec<PathBuf>>,
        settings: BTreeMap<String, Setting>,
    },
    /// Takes back what agents may do with it for good.
    Forget {
        id: String,
    },
    /// Takes back what the agents of another server may do with it for good, with one action or all.
    TakeFrom {
        id: String,
        server: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action: Option<String>,
    },
    /// Forgets the connection with its secrets.
    Disconnect {
        id: String,
    },
    /// Lets a connection that pauses for want of a fresh block list go on; one that is blocked stays off.
    LiftPause {
        id: String,
    },
    /// Whose content stands in `thread`, as [`crate::rights::Marks`].
    Marks {
        thread: String,
    },
    /// The user handed the task of thread `from` over to `to`, which takes its marks along.
    Follow {
        from: String,
        to: String,
    },
    /// Takes the marks off `thread`, as the user looked at what stands in it.
    Unmark {
        thread: String,
    },
    /// The models the server asks by itself.
    Models {},
    /// Keeps `model` in place of the one with its id, with `key` where the user typed one; the key kept before stays only
    /// while the address does.
    SetModel {
        model: ServerModel,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
    },
    RemoveModel {
        id: String,
    },
    /// Asks the model once whether it answers and can use tools.
    CheckModel {
        id: String,
    },
    /// The models with the agents that can work on an order with connected services.
    Agents {},
}

/// A model that work without an open app goes to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerModel {
    pub id: String,
    /// The service as the user calls it.
    pub name: String,
    /// The id of an `ide_agent::ProviderKind`.
    pub kind: String,
    pub address: String,
    /// The model as the service names it.
    pub model: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Models {
    pub models: Vec<ServerModel>,
    /// What [`Call::CheckModel`] found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<Ability>,
    /// What [`Call::Agents`] asks for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<LimitedAgent>,
}

/// An agent that can work on an order with connected services, or why it cannot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimitedAgent {
    pub id: String,
    pub name: String,
    /// Why it cannot at all, in the user's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    /// The ids of the models it can work with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
}

/// What a model showed it can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ability {
    CallsTools,
    /// It answers, but called no tool when asked to, so it can carry out no automation.
    AnswersOnly,
    #[serde(other)]
    Unknown,
}

/// An app the user registered at a service.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnClient {
    pub id: String,
    /// Some services give one out and want it back with every sign-in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
}

impl std::fmt::Debug for OwnClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnClient")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Which service to connect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    /// The one of a recipe, by its id.
    Recipe(String),
    /// An MCP server of the user's own, by the address they typed.
    Address(String),
    /// A web service without an MCP server, by the address all requests go below.
    Web(String),
    /// An MCP server that runs on the server's machine.
    Program(Program),
    /// An RSS or Atom feed, by its address.
    Feed(String),
    /// The user's mailbox, whose password comes as the value of [`Call::Connect`]'s key.
    Mail(Mailbox),
    /// A database, whose password, if it takes one, comes as the value of [`Call::Connect`]'s key.
    Database(Database),
}

/// A database agents read and, only where the user says so, change. Its password is no part of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Database {
    pub engine: Engine,
    /// Whether it has an action that changes it, which the user is asked about every time.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub writable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Engine {
    /// A PostgreSQL server, reached encrypted alone unless it runs on the server's own machine.
    Postgres(Postgres),
    /// The absolute path of an SQLite file on the server's machine.
    Sqlite(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Postgres {
    pub host: String,
    pub port: u16,
    pub user: String,
    /// The name of the database on that server.
    pub database: String,
}

/// A mailbox: read over IMAP without changing anything in it, and sent from over SMTP. Its password is no part of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mailbox {
    pub imap: MailServer,
    pub smtp: MailServer,
    /// The name both servers know the user by.
    pub user: String,
    /// The address mails are sent from.
    pub sender: String,
    /// The senders whose mails agents see, each an address or a domain such as `@example.com`; none for everybody. A
    /// preselection by what a mail says of itself, which anyone can write, and so no proof of who sent it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailServer {
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub tls: Tls,
}

/// How a connection to a mail server becomes encrypted, which it always does before anyone signs in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tls {
    /// As is usual for the port: with STARTTLS on 25, 143, 587 and 2525, from the first byte on any other.
    #[default]
    Usual,
    FromStart,
    Starttls,
    #[serde(other)]
    Unknown,
}

/// A program as it is started, with its variables kept among the secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Program {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
}

impl Program {
    /// The command as a person reads it, which does not tell where one argument ends.
    pub(crate) fn line(&self) -> String {
        let words = std::iter::once(&self.command).chain(&self.args);
        words.map(String::as_str).collect::<Vec<_>>().join(" ")
    }
}

/// How a connected service is spoken with.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Mcp,
    Web,
    Program,
    Mail,
    Feed,
    Database,
    #[serde(other)]
    Unknown,
}

/// What a service knows the user by, as a header.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    pub header: String,
    pub value: String,
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Key")
            .field("header", &self.header)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Call {
    /// The method alone, as the rest may hold secrets.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Call::List {} => "List",
            Call::Connect { .. } => "Connect",
            Call::Again { .. } => "Again",
            Call::Returned { .. } => "Returned",
            Call::GiveUp { .. } => "GiveUp",
            Call::Look { .. } => "Look",
            Call::Change { .. } => "Change",
            Call::Forget { .. } => "Forget",
            Call::TakeFrom { .. } => "TakeFrom",
            Call::Disconnect { .. } => "Disconnect",
            Call::LiftPause { .. } => "LiftPause",
            Call::Marks { .. } => "Marks",
            Call::Follow { .. } => "Follow",
            Call::Unmark { .. } => "Unmark",
            Call::Models {} => "Models",
            Call::SetModel { .. } => "SetModel",
            Call::RemoveModel { .. } => "RemoveModel",
            Call::CheckModel { .. } => "CheckModel",
            Call::Agents {} => "Agents",
        })
    }
}

impl Call {
    pub fn reads(&self) -> bool {
        matches!(
            self,
            Call::List {} | Call::Look { .. } | Call::Marks { .. } | Call::Models {} | Call::Agents {}
        )
    }
}

/// What connecting takes next.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// The client opens `address` in the browser and waits on the loopback `port` for its return.
    Browser { address: String, port: u16, state: String },
    /// The service takes a key, which the user has to type.
    Key { header: String },
    /// The service signs users in only for apps it knows, so the user registers one there that comes back to `redirect`
    /// and types what it is called; `or_key` where a key may do as well.
    Client { redirect: String, or_key: bool },
    /// This server keeps sign-ins in files the agents could read, so while it has any it starts no order with Codex,
    /// which reads the whole home folder. The client asks the user and then the same again as confirmed.
    Confirm,
    /// It is connected under this id.
    Done { id: String },
}

/// The connectors of a server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct List {
    pub connections: Vec<Listed>,
    /// The services this server has a recipe for that is offered.
    pub offered: Vec<Offered>,
}

/// A connection as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    pub id: String,
    pub name: String,
    /// Its address, or the command of a program.
    pub address: String,
    #[serde(default)]
    pub kind: Kind,
    /// The recipe it follows; none for one of the user's own, which nobody checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipe: Option<String>,
    /// Whether that recipe was checked with a real account; an older server does not say so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub checked: bool,
    pub state: State,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projects: Option<Vec<PathBuf>>,
    /// What the block list does to it; none where nothing stands in its way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<Hold>,
}

/// That a connection is blocked, or that there was no fresh block list for a while.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hold {
    pub kind: Held,
    /// Why it is blocked, in the list's own English words.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
    /// When a fresh list came last, in seconds since 1970; none for one that is blocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Held {
    /// It is off, and the user cannot lift that.
    Blocked,
    /// Actions that write pause until a fresh list or [`Call::LiftPause`].
    Writing,
    /// Everything pauses until then.
    All,
    /// The user let it go on without a fresh list.
    Released,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Connected,
    /// The service wants a sign-in anew.
    SignIn,
    /// The last call did not reach it, for this reason.
    Trouble(String),
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offered {
    pub id: String,
    pub name: String,
    pub address: String,
    pub topic: Topic,
    pub sign_in: SignIn,
    pub cost: Cost,
    /// Whether it was checked with a real account; an older server does not say so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub checked: bool,
}

/// One connection as its own view shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connected {
    pub listed: Listed,
    pub actions: Vec<ActionView>,
    pub permits: Vec<PermitView>,
    /// Its last uses, the latest first.
    pub uses: Vec<Used>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionView {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub description: String,
    pub class: Class,
    /// Whether a recipe judges it.
    pub judged: bool,
    pub setting: Setting,
    /// The JSON schema of its arguments.
    #[serde(default)]
    pub schema: Value,
    /// Whether it brings text that strangers can write.
    #[serde(default)]
    pub foreign: bool,
    /// How the server tells what is new there, so that it can start an automation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<Trigger>,
    /// Whether it can be called without free text and without naming an address, as an order has to.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wordless: bool,
    /// Whether text an agent wrote may go into an argument, for those a recipe judges.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub wordings: BTreeMap<String, Wording>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermitView {
    pub role: Role,
    pub project: PathBuf,
    /// Who else gets text; none where it stays in the user's account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// The other server whose agents all have it; none for this server's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<PermitServer>,
    /// The one action it is for, by its name; none for every reading one, and for one that is gone or changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    /// The name of the one automation it is for; none for every agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermitServer {
    pub id: String,
    pub name: String,
}

/// One use of a connection, without what was said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Used {
    /// In seconds since 1970.
    pub at: u64,
    pub project: PathBuf,
    /// The agent's thread as the user knows it.
    pub by: String,
    pub action: String,
    /// Where a writing action went.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub ended: Ended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ended {
    Done,
    /// The service said no or the action failed there.
    Failed,
    /// It was sent, and how it ended is not known.
    Unclear,
    /// The user did not allow it, so it was never sent.
    Declined,
    #[serde(other)]
    Unknown,
}
