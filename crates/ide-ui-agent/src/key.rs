//! The number an agent tab is known by.

/// The number of an agent tab; never reused while the app runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AgentKey(u64);

impl AgentKey {
    pub(crate) const fn new(number: u64) -> AgentKey {
        AgentKey(number)
    }

    /// The number under which the agent tab is known, for a tag or a name.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// An agent tab as the restored state keeps it, opened again by resuming its session.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KeptSession {
    /// The agent's id for the session.
    pub session: String,
}
