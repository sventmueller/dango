//! The agent accounts of one Mac as the iPhone shows and switches them (E238): each agent's accounts with the one its
//! new sessions run with and how much of the plan's windows they used.

use serde::{Deserialize, Serialize};

/// What the id [`Accounts::target`] of a Mac ends in after its prefix.
pub const ACCOUNTS_TARGET: &str = "accounts";

/// The accounts a Mac offers, present only while the user turned accounts on there.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Accounts {
    /// What a command about them names, so that the Mac that offers them carries it out.
    pub target: String,
    /// One entry per agent, in the order of the Mac's menu.
    pub agents: Vec<AgentAccounts>,
}

/// The accounts of one agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentAccounts {
    /// The agent's id, such as `claude` or `codex`.
    pub agent: String,
    /// Its name as the Mac's menu heads its accounts.
    pub name: String,
    /// The own login first.
    pub accounts: Vec<AccountShown>,
}

/// One account of an agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountShown {
    pub id: String,
    pub name: String,
    /// New sessions of the agent run with it.
    pub active: bool,
    /// An API key, which bills by token and has no plan windows.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub key: bool,
    /// The plan's windows of a login, empty until the Mac read them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub usage: Vec<UsageShown>,
}

/// How much of one window of a plan an account used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageShown {
    /// The window, such as `five_hour` or `seven_day`.
    pub window: String,
    /// The share used, in percent.
    pub percent: u8,
}

impl Accounts {
    /// The target of the Mac whose ids start with `prefix`.
    pub fn target_of(prefix: &str) -> String {
        format!("{prefix}-{ACCOUNTS_TARGET}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mac_prefix;

    #[test]
    fn the_target_belongs_to_its_mac() {
        let target = Accounts::target_of("abc.def.1");
        assert_eq!(mac_prefix(&target), "abc.def.1");
    }

    #[test]
    fn an_account_without_extras_writes_only_what_it_has() {
        let account = AccountShown {
            id: "own".into(),
            name: "Mine".into(),
            active: true,
            key: false,
            usage: Vec::new(),
        };
        let json = serde_json::to_string(&account).unwrap();
        assert_eq!(json, r#"{"id":"own","name":"Mine","active":true}"#);
        assert_eq!(serde_json::from_str::<AccountShown>(&json).unwrap(), account);
    }
}
