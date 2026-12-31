//! Automations (E574): a script or an agent's prompt that a server runs by itself in one of its workspaces, by a
//! [`Schedule`] in the server's local time. [`Book`] keeps them with their last runs and says what is due; [`wire`] is
//! what a client asks of them, [`words`] how they read. Running them is the server's part.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

#[cfg(feature = "server")]
mod book;
mod connected;
#[cfg(feature = "server")]
mod inbox;
mod own;
mod report;
mod schedule;
pub mod templates;
pub mod wire;
pub mod words;

use serde::{Deserialize, Serialize};

#[cfg(feature = "server")]
pub use book::{Book, Ending, Marks, NotSet, Shelf};
pub use connected::{Connected, LIMITED_AGENTS, MOST_USES, Sent, SentStep, Source, Step, StepPrint};
#[cfg(feature = "server")]
pub use inbox::{BATCH, Batch, Entry, Inbox};
pub use own::{Brief, LONGEST_REMINDER};
pub use report::{Report, asking, readable, report};
pub use schedule::{Moment, Schedule, Weekday};

/// The longest script or prompt, in bytes.
pub const LONGEST: usize = 256 * 1024;

/// The most issues one run takes.
pub const MOST_ISSUES: u32 = 20;

/// The longest a run may take, in minutes.
pub const LONGEST_RUN: u32 = 12 * 60;

/// The fewest minutes between two looks for something new.
pub const LOOKS_APART: u32 = 5;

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

    /// Whether it runs only where one of its sources has something new, which its schedule says when to look for.
    pub fn watches(&self) -> bool {
        (self.work.services()).is_some_and(|services| services.watched().is_some())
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
    /// Goes to a model of the server that uses connected services; a kind of its own, so an older client neither changes
    /// nor mistakes it.
    Connected(Connected),
    /// Goes to a new tab of an agent like [`Work::Prompt`], which may use the connected services the user chose without
    /// a question; a kind of its own, so an older version neither changes it nor runs it without them.
    Session(Connected),
    /// Becomes an order for one agent alone at another server this one is connected with; a kind of its own, so an older
    /// version does not take it for an order here.
    Distant(Distant),
    /// Tells the user `text` at its time and runs nothing.
    Reminder {
        text: String,
        /// Has the notice leave the text out, as it may repeat what somebody else wrote.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        private: bool,
    },
    /// A report of the central workspace for the user alone.
    Brief(Brief),
    /// One of a newer version, which this one does not run.
    #[serde(other)]
    Unknown,
}

/// An order for another server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Distant {
    pub server: String,
    /// The id of that server's workspace.
    pub project: String,
    /// What the server and the project were called when the user picked them.
    pub server_name: String,
    pub project_name: String,
    pub text: String,
}

impl Work {
    /// The script, prompt or goal; empty where the work has none.
    pub fn text(&self) -> &str {
        match self {
            Work::Script { text, .. }
            | Work::Prompt { text, .. }
            | Work::Order { text, .. }
            | Work::Reminder { text, .. } => text,
            Work::Connected(connected) | Work::Session(connected) => &connected.text,
            Work::Distant(distant) => &distant.text,
            Work::Brief(brief) => &brief.text,
            Work::Issues { .. } | Work::Unknown => "",
        }
    }

    /// Whether a server can run it.
    pub fn is_valid(&self) -> bool {
        match self {
            Work::Issues { most } => (1..=MOST_ISSUES).contains(most),
            Work::Connected(connected) if !connected.is_valid() => false,
            Work::Session(session) if !session.is_session() => false,
            Work::Distant(distant) if distant.server.is_empty() || distant.project.is_empty() => false,
            Work::Brief(brief) => brief.is_valid() && brief.text.len() <= LONGEST,
            Work::Reminder { text, .. } => !text.trim().is_empty() && text.len() <= LONGEST_REMINDER,
            _ => !self.text().trim().is_empty() && self.text().len() <= LONGEST,
        }
    }

    /// What it uses of the connected services beyond asking the user as any agent does.
    pub fn services(&self) -> Option<&Connected> {
        match self {
            Work::Connected(services) | Work::Session(services) => Some(services),
            _ => None,
        }
    }

    /// Whether the Software Factory does it.
    pub fn makes_orders(&self) -> bool {
        matches!(self, Work::Order { .. } | Work::Issues { .. })
    }

    /// Whether only the central workspace sets and runs it.
    pub fn is_central(&self) -> bool {
        matches!(self, Work::Reminder { .. } | Work::Brief(_))
    }

    /// Whether it runs only once the user agreed to all of it.
    pub fn needs_consent(&self) -> bool {
        matches!(self, Work::Connected(_) | Work::Session(_) | Work::Brief(_))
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
    /// The user ended it before it was done.
    Stopped,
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
    /// A service it uses wants the user to sign in again.
    SignIn,
    /// Nobody knows whether one of its steps was carried out.
    Unclear,
    #[serde(other)]
    Unknown,
}

/// An order a run made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunOrder {
    pub id: String,
    pub title: String,
    /// The name of the other server that has it; none for one of this server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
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
    /// What it sent to connected services.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<SentStep>,
    /// Whether it only showed what its steps would send.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trial: bool,
    /// Whether it did not start for a reason that passes by itself or waits for the user elsewhere.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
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
            steps: Vec::new(),
            trial: false,
            held: false,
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

    /// Whether the user did not get what they set the automation up for, whether they took note of that or not.
    pub fn fails(&self) -> bool {
        match self.outcome {
            Outcome::Failed | Outcome::Unknown => true,
            Outcome::Skipped => !self.held,
            Outcome::Running | Outcome::Done | Outcome::Stopped => false,
        }
    }
}
