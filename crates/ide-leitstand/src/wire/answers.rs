//! The factory's answers that are lists or results of plain values, in the form they cross in.

use ide_core::json::{As, Keep, List, Outcome, named_fields};
use ide_factory::{HunkId, OrderId, Refusal, Role, SessionKey};
use ide_git::FileDiff;
use ide_session::LaunchError;
use serde::{Deserialize, Serialize};

named_fields! {
    WorkingSession { title: String, role: Role, key: SessionKey }
}

named_fields! {
    ReviewFile { diff: FileDiff, hunks: Vec<HunkId> }
}

/// The sessions of a folder's orders that work now, each with its title and role.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Working(#[serde(with = "As::<List<WorkingSession>>")] pub Vec<(String, Role, SessionKey)>);

/// The files of an order's diff with the ids of their hunks.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ReviewFiles(#[serde(with = "As::<List<ReviewFile>>")] pub Vec<(FileDiff, Vec<HunkId>)>);

/// The order a new one became, or what refused it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Ordered(
    #[serde(with = "As::<Outcome<Keep<OrderId>, Keep<Vec<Refusal>>>>")] pub Result<OrderId, Vec<Refusal>>,
);

/// The number of the session the factory's registry started, or why it did not start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StartedSession(#[serde(with = "As::<Outcome<Keep<u64>, Keep<LaunchError>>>")] pub Result<u64, LaunchError>);
