//! Automations (E574): a script or an agent's prompt that a server runs by itself in one of its workspaces, by a
//! [`Schedule`] in the server's local time. [`Book`] keeps them with their last runs and says what is due; [`wire`] is
//! what a client asks of them. Running them is the server's part.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

mod book;
mod report;
mod schedule;
pub mod wire;

use serde::{Deserialize, Serialize};

pub use book::{Book, Ending, NotSet};
pub use report::{Report, asking, report};
pub use schedule::{Moment, Schedule, Weekday};

/// The longest script or prompt, in bytes.
pub const LONGEST: usize = 256 * 1024;

/// The most issues one run takes.
pub const MOST_ISSUES: u32 = 20;

/// The longest a run may take, in minutes.
pub const LONGEST_RUN: u32 = 12 * 60;

/// What a server runs by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Automation {
    /// Made by the client that set it first.
    pub id: String,
    pub name: String,
    /// The id of the server's workspace it runs in.
    pub workspace: String,
    pub work: Work,
    pub schedule: Schedule,
    pub on: bool,
    /// How many minutes a run may take; [`LONGEST_RUN`] without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most_minutes: Option<u32>,
}

impl Automation {
    /// How many seconds a run may take.
    pub fn most_seconds(&self) -> u64 {
        u64::from(self.most_minutes.unwrap_or(LONGEST_RUN)) * 60
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Work {
    /// Runs in `sh`, or as its first line `#!…` says.
    Script {
        text: String,
        /// Runs it once more with the next subscription where it failed and the one it had is used up.
        #[serde(default)]
        again_at_limit: bool,
    },
    /// Goes to a new tab of `agent`, a name of the server's catalogue.
    Prompt {
        agent: String,
        text: String,
        /// The permission mode the agent works in, as nobody may be there to answer; the last one picked without it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
    },
    /// Becomes an order of the Software Factory for `text`, titled like the automation.
    Order {
        text: String,
        /// What the result must meet, one per line.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        criteria: String,
        /// Goes the full way with a planner and a reviewer instead of one agent alone.
        #[serde(default)]
        full: bool,
    },
    /// Takes the released issues of the project, the oldest release first, each as an order of one agent.
    Issues {
        /// How many issues one run takes at most.
        most: u32,
    },
    /// One of a newer version, which this one does not run.
    #[serde(other)]
    Unknown,
}

impl Work {
    /// The script, prompt or goal; empty where the work has none.
    pub fn text(&self) -> &str {
        match self {
            Work::Script { text, .. } | Work::Prompt { text, .. } | Work::Order { text, .. } => text,
            Work::Issues { .. } | Work::Unknown => "",
        }
    }

    /// Whether a server can run it.
    pub fn is_valid(&self) -> bool {
        match self {
            Work::Issues { most } => (1..=MOST_ISSUES).contains(most),
            _ => !self.text().trim().is_empty() && self.text().len() <= LONGEST,
        }
    }

    /// Whether the Software Factory does it.
    pub fn makes_orders(&self) -> bool {
        matches!(self, Work::Order { .. } | Work::Issues { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Running,
    Done,
    Failed,
    /// It did not start, for the reason its output says.
    Skipped,
    #[serde(other)]
    Unknown,
}

/// What a run wants of the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Need {
    /// Its agent or order waits for an answer.
    Question,
    /// Its order waits for its changes to be accepted.
    Acceptance,
    /// It found something, or did not say whether it did.
    Finding,
    Failure,
    #[serde(other)]
    Unknown,
}

/// An order a run made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunOrder {
    pub id: String,
    pub title: String,
}

/// One run of an automation; times in seconds since 1970.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub started: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<u64>,
    pub outcome: Outcome,
    /// The end of what the script printed, the agent's last words or why it failed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub output: String,
    /// The tab the agent works in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
    /// What it wants of the user, until that is done or the user has seen it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub need: Option<Need>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub orders: Vec<RunOrder>,
}

impl Run {
    pub fn started(now: u64) -> Run {
        Run {
            started: now,
            ended: None,
            outcome: Outcome::Running,
            output: String::new(),
            tab: None,
            need: None,
            orders: Vec::new(),
        }
    }

    #[must_use]
    pub fn ended(mut self, now: u64, outcome: Outcome, output: String) -> Run {
        self.ended = Some(now);
        self.outcome = outcome;
        self.output = output;
        self
    }

    pub fn is_running(&self) -> bool {
        self.outcome == Outcome::Running
    }
}
