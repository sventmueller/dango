//! The messages of the add-on `servers`. Times are in seconds since 1970.

mod moving;

use ide_core::unknown::{Unknown, keeps_unknown};
use serde::{Deserialize, Serialize};

pub use moving::{
    ArrivalStage, CentralArrives, CentralClaim, CentralHere, CentralLeaves, CentralPlace, CentralStep, CentralWent,
    MoveStands, MoveStep, Moved,
};

/// The code of a refusal of something the user did not allow the other server.
pub const NOT_ALLOWED: &str = "not_allowed";
/// The code of a refusal of a right that this server knows and cannot grant yet.
pub const NOT_YET: &str = "not_yet";
/// The code of a refusal of work beyond what one server may give in a day or have waiting for the user.
pub const TOO_MUCH: &str = "too_much";

/// What the user's own app asks a server about the servers it knows. Each answers [`Servers`] unless it says otherwise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Call {
    List {},
    /// Answers an [`Invitation`] with a new key, which works for one connection and a few minutes.
    Invite {},
    /// Connects this server with the one that `server` invites to; what it had with that server before is gone.
    Link {
        /// The key of the invitation this server gave, which the other server was handed.
        own: String,
        server: Invitation,
        /// What the other server may do here.
        allowed: Vec<ServerGrant>,
    },
    /// What `server` may do here from now on, in place of what it could.
    Allow {
        server: String,
        allowed: Vec<ServerGrant>,
    },
    /// Ends every connection with `server` and forgets it.
    Unlink {
        server: String,
    },
    /// Something about the central workspace, for the user's own app alone. Answers a [`CentralPlace`].
    Central {
        step: CentralStep,
    },
}

/// All that a connected server can ask. An answer is as the asked server allows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Ask {
    /// Answers a [`SharedState`].
    State {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        claim: Option<Claim>,
    },
    /// Where the asking server may have work done or use services. Answers [`Offers`].
    Offers {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        claim: Option<Claim>,
    },
    /// To carry out work. The same `id` again never starts it twice. Answers a [`Standing`] at once, while the user is
    /// still asked.
    Work {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        claim: Option<Claim>,
        /// The asking server's id of it, given before it was sent the first time.
        id: String,
        errand: Errand,
    },
    /// What became of the work `id`. One that never came is refused from then on. Answers a [`Standing`].
    Look { id: String },
    /// The services of a project that fit `query`, with their actions. Answers a [`Services`].
    Services {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        claim: Option<Claim>,
        project: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        query: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        connection: Option<String>,
    },
    /// To use a service that the asked server connected. The answer, a [`Served`], comes once the user agreed, and
    /// nobody is asked any more once the asking server hangs up.
    Connector {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        claim: Option<Claim>,
        project: String,
        connection: String,
        action: String,
        /// A JSON object.
        arguments: serde_json::Value,
    },
    /// Which central workspace the asking server has, whatever it may do here. Answers the same of the asked one, a
    /// [`CentralClaim`].
    Central { claim: CentralClaim },
    /// A step of the move `id`, which the user began at both servers. Answers [`Moved`].
    Move { id: String, step: MoveStep },
}

/// Work for another server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Errand {
    /// A new thread of `agent` that gets `text`.
    Start {
        project: String,
        agent: String,
        text: String,
    },
    /// Another message for the thread that the work `of` started.
    Continue { of: String, text: String },
    /// A work order for one agent alone in a closed environment, whose result the user accepts.
    Order {
        project: String,
        title: String,
        text: String,
    },
}

/// Where work stands at the server that carries it out, without anything of what came of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Standing {
    pub id: String,
    pub stage: Stage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// The user has not agreed yet, on that server.
    Asked,
    Running,
    /// It waits for the user, as for an answer or to have its result accepted.
    Waiting,
    Done,
    Failed,
    /// The user said no.
    Refused,
    /// Nobody answered in time, or the servers were disconnected before.
    Lapsed,
    /// The user stopped it.
    Stopped,
    /// It never came there and is not taken any more.
    Missing,
    #[serde(other)]
    Unknown,
}

impl Stage {
    /// Whether nothing more comes of it.
    pub fn is_over(self) -> bool {
        matches!(
            self,
            Stage::Done | Stage::Failed | Stage::Refused | Stage::Lapsed | Stage::Stopped | Stage::Missing
        )
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offers {
    pub projects: Vec<Offer>,
}

/// What a server lets another one do in one project beside seeing it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub project: String,
    pub name: String,
    /// The agents that work there; none where it gives no work.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<String>,
    /// Whether it takes work orders there, asking the user first.
    #[serde(default)]
    pub orders: bool,
    /// Whether an automation's order starts there without the user being asked.
    #[serde(default)]
    pub unasked: bool,
    #[serde(default)]
    pub connectors: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Services {
    /// The names of the connections of the project.
    pub connections: Vec<String>,
    pub actions: Vec<Action>,
}

/// An action of a connected service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub connection: String,
    pub action: String,
    pub description: String,
    /// The JSON schema of its arguments.
    pub arguments: serde_json::Value,
    pub only_reads: bool,
}

/// What came of the use of a service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Served {
    pub parts: Vec<Part>,
    /// That the service said no, or nothing was sent.
    #[serde(default)]
    pub failed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Text(String),
    Picture { media_type: String, base64: String },
}

/// Who the asking server says is behind an ask. Nothing proves it, so it never adds a right.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    /// The thread, the automation or the like, in words.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
    /// That an automation asks, which nobody follows.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automation: bool,
    /// The server the work came to the asking one from, where it did not begin there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

/// What the user can allow another server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum Right {
    State,
    /// Has work done, each instruction of which the user sees first.
    Work,
    /// Beside [`Right::Work`]: its automations make work orders without the user being asked.
    Orders,
    Connectors,
    /// One of a later version, which stays in the list and allows nothing here.
    #[serde(skip)]
    Unknown(Unknown),
}

keeps_unknown!(Right);

impl Eq for Right {}

/// What another server may do in one project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerGrant {
    /// The id of the asked server's workspace.
    pub project: String,
    pub rights: Vec<Right>,
}

/// What a server gives to be handed to another one, which connects with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invitation {
    /// The fingerprint of its certificate, which a new installation changes.
    pub server: String,
    pub name: String,
    /// Whether it runs on a Mac.
    #[serde(default)]
    pub mac: bool,
    /// The key it will prove itself with, public half.
    pub public: String,
    /// Where it is reached in the tailnet, the best first.
    pub addresses: Vec<String>,
}

/// A server and the ones it knows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Servers {
    /// As [`Invitation::server`].
    pub server: String,
    pub name: String,
    #[serde(default)]
    pub mac: bool,
    /// The rights it can grant.
    pub rights: Vec<Right>,
    /// The projects it can grant them for.
    pub projects: Vec<Project>,
    pub known: Vec<Known>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    /// The id of the workspace.
    pub project: String,
    pub name: String,
}

/// A server that another one is connected with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    pub server: String,
    pub name: String,
    #[serde(default)]
    pub mac: bool,
    /// What it may do here.
    pub allowed: Vec<ServerGrant>,
    pub contact: Contact,
    /// When either side last reached the other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<u64>,
    /// What it let this server see last, of the time in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<SharedState>,
}

/// How a server stands with another one now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Contact {
    Connected,
    /// It does not answer, as while it sleeps, and is tried again.
    Away,
    /// It does not know this one any more: the user disconnected them there, or it was installed anew.
    Ended,
    /// It is of a version from before servers connect.
    Outdated,
    /// Neither reached the other for so long that they have to be connected anew.
    Lapsed,
    #[default]
    #[serde(other)]
    Unknown,
}

/// What one server shows another: titles, conditions, counts and times, and nothing of what stands in a thread.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedState {
    /// When it was so.
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub central: Option<CentralMark>,
    pub projects: Vec<ProjectState>,
}

/// Which central workspace a server has.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CentralMark {
    pub id: String,
    /// Rises each time it moves to another server.
    pub number: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectState {
    pub title: String,
    pub waiting: u32,
    pub running: u32,
    /// Those that wait first; a server leaves out some where there are very many, which the counts still hold.
    pub entries: Vec<SharedEntry>,
}

/// A thread, an order or an automation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedEntry {
    pub title: String,
    pub condition: Condition,
    /// Since when it waits or runs, or when it comes next.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Condition {
    Waiting,
    Running,
    /// An automation that comes at the time.
    Planned,
    #[serde(other)]
    Unknown,
}
