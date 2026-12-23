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
    /// From the planner's proposal, else low; the measured class can only raise it (E163).
    #[default]
    Automatic,
    Fixed(RiskClass),
}

/// The course an order takes, as the user chose it (E220).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Flow {
    /// The planner writes specification and criteria, which wait at G1; where no reviewer of another vendor is ready
    /// the folder runs in stage 1 and the order goes as [`Flow::Direct`].
    #[default]
    Planned,
    /// The user's criteria, straight to the builder; the reviewer still judges where one is ready.
    Direct,
}

impl Flow {
    pub fn is_planned(&self) -> bool {
        *self == Flow::Planned
    }
}

/// A file the order brings along (E219), frozen when it starts.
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
    /// The expected risk class.
    pub risk: RiskChoice,
    /// The path scope; empty for none.
    pub scope: Vec<String>,
    /// An own budget instead of the default.
    pub budget: Option<Budget>,
    /// A fixed entry per role instead of its ranked list (from stage 2).
    pub casting: BTreeMap<Role, RankEntry>,
    /// Skip G1 (only for class low, only where the project allows it, never for an order from an issue).
    pub skip_spec_approval: bool,
    /// The issue the order comes from (E176); its text is foreign text.
    #[serde(default)]
    pub issue: Option<IssueOrigin>,
    /// A scout's proposal of a rule change, whose criteria the scout's specification brings (B47).
    #[serde(default)]
    pub rule_proposal: bool,
    /// With or without the planner (E220).
    #[serde(default)]
    pub flow: Flow,
    /// The files the order brings along (E219).
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

named_fields! {
    Cast { role: Role, entry: Option<RankEntry> }
}

/// A change of an option after the order was created (E185).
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
