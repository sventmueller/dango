//! What a client asks the add-on `automations` of a server (`ide_wire::capability::AUTOMATIONS`).

use serde::{Deserialize, Serialize};

use crate::{Automation, Run};

/// What a client asks of a server's automations. Each answers [`AutomationList`], but [`Call::Output`] a [`Run`],
/// [`Call::Runs`] a [`RunList`], [`Call::Targets`] a [`Targets`] and [`Call::Project`] and [`Call::Release`] a [`ProjectOrders`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Call {
    List {},
    /// Adds the automation or takes it in place of the one with its id.
    Set {
        automation: Automation,
    },
    /// The user agrees to the automation as it was listed with `mark`; refused where anything it stands for has changed
    /// since.
    Agree {
        id: String,
        mark: String,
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
        /// A trial: what its steps would send is shown and not sent, and no entry counts as dealt with.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        dry: bool,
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
    /// The projects of other servers that take work orders from this one, answered with [`Targets`].
    Targets {},
}

/// Where an automation can make orders beyond its own server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Targets {
    pub targets: Vec<Target>,
    /// The names of the connected servers that could not be asked now.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub away: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    pub server: String,
    pub server_name: String,
    pub project: String,
    pub project_name: String,
    /// Whether the orders begin there without the user being asked.
    #[serde(default)]
    pub unasked: bool,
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
    /// Whether the server's agents work with connected services in sessions ([`crate::Work::Session`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sessions: bool,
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
    /// The permission mode its next thread begins in, the last one picked; none where that is the agent's own to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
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
    /// Whether it does nothing until the user agrees to it as it is now, by setting it once more in the app.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waits: bool,
    /// Where it waits so, the mark of all that agreeing would hold for now, its model's address, accounts and actions
    /// among it, which [`Call::Agree`] hands back; none where the server cannot tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
}

impl Call {
    /// The client's id of the call, for one that does more when it is repeated.
    pub fn once(&self) -> Option<&str> {
        match self {
            Call::Run { once, .. } => Some(once),
            Call::List {}
            | Call::Set { .. }
            | Call::Agree { .. }
            | Call::Remove { .. }
            | Call::Switch { .. }
            | Call::Output { .. }
            | Call::Runs { .. }
            | Call::Pause { .. }
            | Call::Seen { .. }
            | Call::Project { .. }
            | Call::Release { .. }
            | Call::Targets {} => None,
        }
    }
}
