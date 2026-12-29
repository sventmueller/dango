//! How the central workspace goes from one server to another (docs/phase-44.md, E639).

use serde::{Deserialize, Serialize};

use super::CentralMark;

/// What the user's own app wants of the central workspace of a server. Each answers a [`CentralPlace`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum CentralStep {
    Look {},
    /// Waits for that of the server `from`, which may see `projects` here.
    Await {
        from: String,
        /// The id of the move that goes on; none for a new one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        projects: Vec<String>,
    },
    /// Stops the one here and brings it to the server `to`, which waits for it under `id`.
    Move {
        to: String,
        id: String,
    },
    /// Goes back: the one here works again, or nothing is awaited here any more.
    Stop {},
    /// Gives the one here up for good, as another connected server has one too.
    GiveUp {},
    /// Begins one here: that which `arrived` whole from a server that is not connected any more, or a new one.
    Begin {
        arrived: bool,
    },
    /// Deletes the old copies here.
    DropOld {},
}

/// The central workspace of a server as the user's own app sees it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CentralPlace {
    /// Whether this server can have one.
    #[serde(default)]
    pub can: bool,
    /// The one it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub here: Option<CentralHere>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaves: Option<CentralLeaves>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrives: Option<CentralArrives>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub went: Option<CentralWent>,
    /// The connected servers that have one too, so that the one here holds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<String>,
    /// When the last old copy goes by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_until: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CentralHere {
    pub mark: CentralMark,
    /// Whether the user has it switched on.
    pub on: bool,
    /// Whether it holds anything.
    pub used: bool,
    /// How many bytes it has.
    #[serde(default)]
    pub bytes: u64,
    /// The cards that wait for the user, which lapse.
    #[serde(default)]
    pub cards: u32,
    /// The drafts that wait for them.
    #[serde(default)]
    pub drafts: u32,
    /// Whether an agent works for it, which is stopped.
    #[serde(default)]
    pub works: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CentralLeaves {
    pub id: String,
    pub to: String,
    /// Whether it is on its way now; else it broke off.
    pub runs: bool,
    /// None before it is known how many there are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(default)]
    pub sent: u64,
    /// Why it broke off, for the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CentralArrives {
    pub id: String,
    pub from: String,
    pub stage: ArrivalStage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArrivalStage {
    Awaited,
    Comes,
    /// All of it is there, and only the other server knows whether it gave its own up.
    Whole,
    #[serde(other)]
    Unknown,
}

/// The one a server had is at another one now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CentralWent {
    /// Empty where it did not move but was given up.
    pub id: String,
    pub to: String,
    pub at: u64,
    /// Whether the other server said that it began.
    pub told: bool,
}

/// What one server tells the other of its central workspace, each time they look at each other.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CentralClaim {
    /// The one it has and uses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<CentralMark>,
    /// Whether it is on its way to another server, so that what was told before still holds.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub moves: bool,
}

/// A step of a move, asked by the old server but for [`MoveStep::Stands`]. Each answers [`Moved`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum MoveStep {
    /// What comes. The answer says how many files are there already.
    Begins {
        /// The version of the form of the files.
        form: u64,
        central: String,
        /// The number it will have at the new server.
        number: u64,
        files: u64,
        bytes: u64,
        digest: String,
    },
    /// The next piece of the next file.
    Piece {
        name: String,
        /// Of the whole file.
        size: u64,
        hash: String,
        at: u64,
        /// In base64.
        content: String,
    },
    /// Whether all is there as it was announced; refused where not.
    Ended {},
    /// The old server gave its right up for good, so the new one begins.
    HandedOver { digest: String },
    /// The new server asks how it stands.
    Stands {},
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    /// How many files are there.
    #[serde(default)]
    pub files: u64,
    pub stands: MoveStands,
    /// Of what was handed over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveStands {
    #[default]
    UnderWay,
    HandedOver,
    /// The user went back, or there is no such move.
    Over,
    #[serde(other)]
    Unknown,
}
