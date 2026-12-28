//! What a client asks the add-on `automations` of a server (`ide_wire::capability::AUTOMATIONS`).

use serde::{Deserialize, Serialize};

use crate::{Automation, Run};

/// What a client asks of a server's automations. Each answers [`AutomationList`], but [`Call::Output`] a [`Run`],
/// [`Call::Runs`] a [`RunList`] and [`Call::Project`] and [`Call::Release`] a [`ProjectOrders`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Call {
    List {},
    /// Adds the automation or takes it in place of the one with its id.
    Set {
        automation: Automation,
    },
    /// Forgets it; what runs of it runs on.
    Remove {
        id: String,
    },
    Switch {
        id: String,
        on: bool,
    },
    /// Runs it now, whether it is on or not.
    Run {
        id: String,
        once: String,
    },
    /// Its last run, or the one that began at `started`, with all of the output that was kept.
    Output {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        started: Option<u64>,
    },
    /// Its kept runs, answered with a [`RunList`].
    Runs {
        id: String,
    },
    /// Holds every schedule of the server until it is switched off again; what runs, runs on.
    Pause {
        on: bool,
    },
    /// The user took note of what the run that began at `started` wants.
    Seen {
        id: String,
        started: u64,
    },
    /// What the project of a workspace has beside its automations, answered with [`ProjectOrders`].
    Project {
        workspace: String,
    },
    /// Releases the issue at `url` for work as the user read it, whose text has the hash `hash`; answered with
    /// [`ProjectOrders`].
    Release {
        workspace: String,
        url: String,
        hash: String,
    },
}

/// The recurring orders and the waiting issues of a project, as its Software Factory has them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectOrders {
    /// The recurring orders of its workflow file, which only that file changes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recurring: Vec<Recurring>,
    /// The issues that wait for a maintainer's release.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<WaitingIssue>,
    /// Why the issues could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recurring {
    pub title: String,
    /// When it is due, in the user's words.
    pub when: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingIssue {
    pub number: u64,
    pub title: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    pub body: String,
    /// The hash of its title and body.
    pub hash: String,
    /// Why it is not released already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// The automations a server keeps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationList {
    /// How far the server's local time is ahead of UTC, in minutes, which the schedules go by.
    pub offset: i32,
    pub automations: Vec<ListedAutomation>,
    /// The agents installed on the server, which a prompt can go to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<PromptAgent>,
    /// Whether every schedule waits until the user goes on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    /// Whether the server has a Software Factory, which does the work that makes orders.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub orders: bool,
}

/// The kept runs of an automation, the latest first, each with the end of its output alone.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunList {
    pub runs: Vec<Run>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptAgent {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedAutomation {
    pub automation: Automation,
    /// When it runs next, in seconds since 1970; none while it is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<u64>,
    /// Its last run, with the end of its output alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<Run>,
    /// Whether it was switched off because its runs kept failing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gave_up: bool,
    /// Its runs that want something of the user, the latest first, each with the end of its output alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<Run>,
}

impl Call {
    /// The client's id of the call, for one that does more when it is repeated.
    pub fn once(&self) -> Option<&str> {
        match self {
            Call::Run { once, .. } => Some(once),
            Call::List {}
            | Call::Set { .. }
            | Call::Remove { .. }
            | Call::Switch { .. }
            | Call::Output { .. }
            | Call::Runs { .. }
            | Call::Pause { .. }
            | Call::Seen { .. }
            | Call::Project { .. }
            | Call::Release { .. } => None,
        }
    }
}
