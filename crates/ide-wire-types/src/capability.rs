//! What a client or a server can do, by name (docs/phase-32.md, E481): both sides name it in [`crate::Hello`] and
//! [`crate::Welcome`], and everything that depends on the other side asks [`Capabilities::can`].
//!
//! Most names are those of a subject: who names it takes its methods and hears its news. The names are open: one this
//! build does not know is kept and changes nothing. Names without a dot belong to the core and the add-ons listed here;
//! anyone else names an add-on `domain.name` after a domain of their own. What every peer of protocol 6 can do has no
//! name.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

pub const TERMINALS: &str = "terminal";
/// A terminal's stream may come in the frames of `crate::frames`, which `terminal/attach` asks for.
pub const FRAMES: &str = "frames";
/// Agent sessions the server runs.
pub const SESSIONS: &str = "session";
/// What a session's thread and its news are read by; a server with sessions has it.
pub const FEED: &str = "feed";
/// What the programs behind the sessions have of their own, such as plugins and MCP servers.
pub const AGENT: &str = "agent";
/// The policy of the app's own agent.
pub const OWN: &str = "own";
/// The agent and terminal tabs the server keeps.
pub const TABS: &str = "tab";
/// The list of workspaces the server owns.
pub const WORKSPACES: &str = "workspace";
pub const DEVICES: &str = "device";
pub const NETWORK: &str = "network";
/// Large messages may come in pieces, which `ide-rpc` cuts and joins.
pub const PIECES: &str = "pieces";
/// The client sends a sign of life every little while from a thread of its own, so one that stays silent is gone.
pub const HEARTBEAT: &str = "heartbeat";
/// The client reads what the server tells it by itself between the answers to its calls; one without it hears nothing.
pub const EVENTS: &str = "events";

/// The add-on of the orders an agent factory runs in the server.
pub const ORDERS: &str = "orders";
/// The add-on of the phone's app: what it shows of the server and the commands it sends.
pub const PHONE: &str = "phone";
/// The add-on of the windows of a desktop client: what they show, and what only they know.
pub const WINDOW: &str = "window";
/// The add-on of the CI services of the server's folders, which takes the user's rules for them.
pub const CI: &str = "ci";
/// The add-on of the agents' accounts a server keeps on its own machine.
pub const ACCOUNTS: &str = "accounts";
/// The add-on of the scripts and prompts a server runs by a schedule.
pub const AUTOMATIONS: &str = "automations";
/// The add-on of the tools a server gives its agents: what of them only a desktop client can carry out, and what it asks
/// the user for them.
pub const TOOLS: &str = "tools";
/// The add-on of the services a server connects for its agents.
pub const CONNECTORS: &str = "connectors";
/// The add-on of the workspace above all others, which only the user's own app hears of.
pub const CENTRAL: &str = "central";
/// The add-on of the other servers a server knows: the user's own app connects two of them by it, and what one asks the
/// other goes by it as well, over a connection that carries nothing else.
pub const SERVERS: &str = "servers";
/// The add-on of what the workspace above all others reads of the user's Mac, which only the user's own app hears of.
pub const MAC_SOURCES: &str = "mac_sources";
/// The add-on of how agents use other apps of the user's Mac, which only the user's own app hears of.
pub const MAC_CONTROL: &str = "mac_control";
/// The server may reach the phone over the cloud as well.
pub const CLOUD: &str = "cloud";

/// What this build knows beyond the add-ons.
const CORE: [&str; 12] = [
    TERMINALS, FRAMES, SESSIONS, FEED, AGENT, OWN, TABS, WORKSPACES, DEVICES, NETWORK, PIECES, HEARTBEAT,
];

/// The subjects every peer takes, which therefore no capability names.
const ALWAYS: [&str; 2] = ["connection", "server"];

/// Whether the methods of `subject` are the core's own rather than an add-on's.
pub fn is_core(subject: &str) -> bool {
    ALWAYS.contains(&subject) || CORE.contains(&subject)
}

/// The names of what one side can do.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Capabilities(BTreeSet<String>);

impl Capabilities {
    /// What this build knows of the connection, workspaces, tabs, sessions and terminals.
    pub fn core() -> Capabilities {
        Capabilities::default().with(&CORE)
    }

    #[must_use]
    pub fn with(mut self, names: &[&str]) -> Capabilities {
        self.0.extend(names.iter().map(|name| (*name).to_owned()));
        self
    }

    #[must_use]
    pub fn without(mut self, name: &str) -> Capabilities {
        self.0.remove(name);
        self
    }

    pub fn can(&self, name: &str) -> bool {
        self.0.contains(name)
    }

    /// The names, sorted.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_peer_can_what_it_names_and_an_unknown_name_is_kept() {
        let named: Capabilities = serde_json::from_str(r#"["org.example.holograms","tab"]"#).unwrap();
        assert!(named.can(TABS) && named.can("org.example.holograms"));
        assert!(!named.can(SESSIONS), "a server without sessions names none");
        assert_eq!(
            serde_json::to_string(&named).unwrap(),
            r#"["org.example.holograms","tab"]"#
        );
    }

    #[test]
    fn the_names_of_the_core_have_no_dot_as_those_of_others_do() {
        let own = Capabilities::core()
            .with(&[
                EVENTS,
                ORDERS,
                PHONE,
                WINDOW,
                CI,
                ACCOUNTS,
                AUTOMATIONS,
                TOOLS,
                CONNECTORS,
                CENTRAL,
                SERVERS,
                MAC_SOURCES,
                MAC_CONTROL,
                CLOUD,
            ])
            .with(&ALWAYS);
        for name in own.names() {
            assert!(
                name.chars().all(|letter| letter.is_ascii_lowercase() || letter == '_'),
                "{name}"
            );
        }
        assert!(!is_core(ORDERS) && !is_core("org.example.holograms"));
    }
}
