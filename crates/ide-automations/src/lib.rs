//! Automations (E574): a script or an agent's prompt that a server runs by itself in one of its workspaces, by a
//! [`Schedule`] in the server's local time. [`Book`] keeps them with their last runs and says what is due; [`wire`] is
//! what a client asks of them. Running them is the server's part.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

mod book;
mod schedule;
pub mod wire;

use serde::{Deserialize, Serialize};

pub use book::{Book, NotSet};
pub use schedule::{Moment, Schedule, Weekday};

/// The longest script or prompt, in bytes.
pub const LONGEST: usize = 256 * 1024;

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
    /// One of a newer version, which this one does not run.
    #[serde(other)]
    Unknown,
}

impl Work {
    pub fn text(&self) -> &str {
        match self {
            Work::Script { text, .. } | Work::Prompt { text, .. } => text,
            Work::Unknown => "",
        }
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
}

impl Run {
    pub fn started(now: u64) -> Run {
        Run {
            started: now,
            ended: None,
            outcome: Outcome::Running,
            output: String::new(),
            tab: None,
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
