//! What the user chooses for an order, in the sheet "Neuer Auftrag" (E185) and later.

use std::collections::BTreeMap;

use ide_core::json::{As, named_fields};
use serde::{Deserialize, Serialize};

use crate::budget::Budget;
use crate::issue_origin::IssueOrigin;
use crate::routing::RankEntry;
use crate::station::{RiskClass, Role};

/// The expected risk class as the user chose it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "risk", content = "class")]
pub enum RiskChoice {
    /// From the planner's proposal, else low; the measured class can only raise it.
    #[default]
    Automatic,
    Fixed(RiskClass),
}

/// The course an order takes, as the user chose it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Flow {
    /// The planner writes specification and criteria, which wait at G1; where no reviewer of another vendor is ready
    /// the folder runs in stage 1 and the order goes as [`Flow::Direct`].
    #[default]
    Planned,
    /// The user's criteria, straight to the builder; the reviewer still judges where one is ready.
    Direct,
    /// One agent works, then the gates and the user judge: neither planner nor reviewer, and criteria only where the user
    /// has some.
    Single,
}

impl Flow {
    pub fn is_planned(&self) -> bool {
        *self == Flow::Planned
    }

    /// Whether another agent judges the work before the user does.
    pub fn is_reviewed(self) -> bool {
        self != Flow::Single
    }
}

/// A file the order brings along, frozen when it starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    /// Where the agents read it: relative to the worktree for a file of the project, else absolute in the order's
    /// folder.
    pub path: String,
    /// Whether it is a file of the project, which the worktree holds at the base commit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_project: bool,
    /// The SHA-256 of its content when the order started.
    pub sha256: String,
}

/// What the user asked for in the sheet.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NewOrder {
    pub title: String,
    /// The goal, several lines.
    pub goal: String,
    /// The criteria, one per line.
    pub criteria: String,
    pub risk: RiskChoice,
    /// The path scope; empty for none.
    pub scope: Vec<String>,
    /// An own budget instead of the default.
    pub budget: Option<Budget>,
    /// A fixed entry per role instead of its ranked list (from stage 2).
    pub casting: BTreeMap<Role, RankEntry>,
    /// Skip G1 (only for class low, only where the project allows it, never for an order from an issue).
    pub skip_spec_approval: bool,
    /// The issue the order comes from; its text is foreign text.
    #[serde(default)]
    pub issue: Option<Box<IssueOrigin>>,
    /// A scout's proposal of a rule change, whose criteria the scout's specification brings.
    #[serde(default)]
    pub rule_proposal: bool,
    /// With or without the planner.
    #[serde(default)]
    pub flow: Flow,
    /// The files the order brings along.
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    /// The automation that asked for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation: Option<String>,
    /// The connected services a single agent's order reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub services: Option<Box<crate::services::OrderServices>>,
    /// The other server it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elsewhere: Option<Box<Elsewhere>>,
}

/// The server of the user's that asked for an order, under its own id of it. The order's text is foreign, and its agent
/// works in a closed environment without any connected service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Elsewhere {
    pub server: String,
    pub name: String,
    pub id: String,
}

named_fields! {
    Cast { role: Role, entry: Option<RankEntry> }
}

/// A change of an option after the order was created.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "option", content = "value")]
pub enum OptionChange {
    /// The expected risk class; until the build begins.
    Risk(RiskChoice),
    /// The path scope; until the build begins.
    Scope(Vec<String>),
    /// The budget; at any time, never below what is spent.
    Budget(Option<Budget>),
    /// A fixed entry for a role, or its ranked list again; until the role's station begins.
    Casting(#[serde(with = "As::<Cast>")] (Role, Option<RankEntry>)),
    /// Skipping G1; until the specification begins.
    SkipSpecApproval(bool),
}
