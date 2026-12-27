//! What a client asks the add-on `automations` of a server (`ide_wire::capability::AUTOMATIONS`).

use serde::{Deserialize, Serialize};

use crate::{Automation, Run};

/// What a client asks of a server's automations. Each answers [`AutomationList`], [`Call::Output`] a [`Run`].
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
    /// Its last run with all of the output that was kept.
    Output {
        id: String,
    },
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
}

impl Call {
    /// The client's id of the call, for one that does more when it is repeated.
    pub fn once(&self) -> Option<&str> {
        match self {
            Call::Run { once, .. } => Some(once),
            Call::List {} | Call::Set { .. } | Call::Remove { .. } | Call::Switch { .. } | Call::Output { .. } => None,
        }
    }
}
