//! The connected services a single agent's order reads (docs/phase-42.md, E617), as the order keeps them. An order from
//! another server has the same closed environment and no service at all (docs/phase-44.md, E645).

use serde::{Deserialize, Serialize};

use crate::routing::{Agent, AgentStatus, Capabilities, RankEntry};

/// The most actions one order may read with.
pub const MOST_USES: usize = 12;

/// What an agent that works under the hull is called among the paths to agents, so that nothing said of the user's own
/// installation counts for it.
const LIMITED: &str = "limited-";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderServices {
    /// The agent that works, by its program: `claude`, `codex` or `opencode`.
    pub agent: String,
    /// The server's model it works with, by its id there.
    pub model: String,
    pub uses: Vec<ServiceUse>,
    /// The server's mark of what the user agreed to; empty until they did.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub agreed: String,
}

/// A reading action of a connection, by the connection's id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceUse {
    pub connection: String,
    pub action: String,
}

/// What an order's agent read over a connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceRead {
    /// The connection as the user called it then.
    pub connection: String,
    pub action: String,
    /// The service gave no answer or refused.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub failed: bool,
}

/// Why an order gets no connected services.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoServices {
    /// Only a single agent's order reads them.
    NotSingle,
    /// Its text is not the user's own, which no release changes.
    ForeignText,
    /// It came from another server, whose orders read no connected service.
    Elsewhere,
    /// Nothing, too much or an unnamed agent or model was chosen.
    Incomplete,
    NotAgreed,
}

impl OrderServices {
    /// The entry its agent runs as.
    pub fn entry(&self) -> RankEntry {
        RankEntry::new(Agent::Acp(format!("{LIMITED}{}", self.agent)))
    }

    pub(crate) fn is_complete(&self) -> bool {
        let named = |name: &String| !name.trim().is_empty();
        let uses = self.uses.iter().all(|one| named(&one.connection) && named(&one.action));
        uses && self.names_a_worker() && (1..=MOST_USES).contains(&self.uses.len())
    }

    /// Whether it says which agent works with which model.
    pub(crate) fn names_a_worker(&self) -> bool {
        !self.agent.trim().is_empty() && !self.model.trim().is_empty()
    }

    /// What the factory knows of `entry`: the server proves the hull and the agent before each start.
    pub(crate) fn status(entry: &RankEntry) -> AgentStatus {
        let mut status = AgentStatus::ready(&entry.agent);
        status.capabilities = Capabilities {
            builds: true,
            ..status.capabilities
        };
        status
    }
}

/// The program's name of an agent under the hull, `None` for every other path.
pub fn limited_agent(agent: &Agent) -> Option<&str> {
    match agent {
        Agent::Acp(name) => name.strip_prefix(LIMITED),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_under_the_hull_is_none_of_the_users_paths() {
        let services = OrderServices {
            agent: "claude".into(),
            ..OrderServices::default()
        };
        let entry = services.entry();
        assert_eq!(limited_agent(&entry.agent), Some("claude"));
        assert_eq!(limited_agent(&Agent::Claude), None);
        assert!(!Capabilities::of(&entry.agent).builds, "nothing else starts it");
        assert!(OrderServices::status(&entry).capabilities.builds);
    }
}
