//! What a client asks the add-on `accounts` of a server (`ide_wire::capability::ACCOUNTS`), which keeps the accounts of
//! the agents on its own machine (E575). A login stays there: the user signs in in a terminal on the server.

use serde::{Deserialize, Serialize};

/// What a client asks of a server's accounts; agents go by `Harness::id`. Each answers [`AccountList`], [`Call::Add`]
/// [`Added`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Call {
    List {},
    /// Makes room for another subscription, which the user signs in to with the answer's command.
    Add {
        agent: String,
        name: String,
        once: String,
    },
    Rename {
        agent: String,
        account: String,
        name: String,
    },
    /// Forgets the account with its login; the own one stays.
    Remove {
        agent: String,
        account: String,
    },
    /// Has new sessions run with the account.
    Activate {
        agent: String,
        account: String,
    },
    /// Whether another subscription takes over once one reaches its limit.
    SetAutomatic {
        on: bool,
    },
}

/// The accounts a server keeps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountList {
    pub automatic: bool,
    pub agents: Vec<AgentAccounts>,
}

/// The accounts of one agent, its own login first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentAccounts {
    pub agent: String,
    pub name: String,
    /// The account new sessions run with.
    pub active: String,
    pub accounts: Vec<ListedAccount>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedAccount {
    pub id: String,
    pub name: String,
    /// Whether it is the agent's own login, which stays.
    pub own: bool,
    /// Until when it waits for its limit to start over, in seconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waits_until: Option<u64>,
}

/// An account that was added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Added {
    pub account: String,
    /// The shell line that signs in to it, on the server.
    pub sign_in: String,
}

impl Call {
    /// The client's id of the call, for one that does more when it is repeated.
    pub fn once(&self) -> Option<&str> {
        match self {
            Call::Add { once, .. } => Some(once),
            Call::List {}
            | Call::Rename { .. }
            | Call::Remove { .. }
            | Call::Activate { .. }
            | Call::SetAutomatic { .. } => None,
        }
    }
}
