//! What the agents of a supervisor started, for the record of processes a crash would leave behind.

use std::sync::{Arc, Weak};

use ide_core::{LockRepairing, ProcessId};

use super::repair::Locked;
use super::{Shared, Supervisor};
use crate::agent_tree::{AgentTree, Held};

/// A supervisor that may be gone, for a listener on it that must not keep it.
pub(crate) struct WeakSupervisor(Weak<Shared>);

impl WeakSupervisor {
    pub(crate) fn upgrade(&self) -> Option<Supervisor> {
        self.0.upgrade().map(|register| Supervisor { register })
    }
}

impl Supervisor {
    pub(crate) fn downgrade(&self) -> WeakSupervisor {
        WeakSupervisor(Arc::downgrade(&self.register))
    }

    /// The processes below agent `id` as the last look at them found them; none for another process.
    pub(crate) fn descendants(&self, id: ProcessId) -> Vec<u32> {
        let tree = self.register.0.locked().agent_trees.get(&id).cloned();
        tree.map_or_else(Vec::new, |tree| {
            let tree = tree.lock_repairing("the processes below an agent", |_| {});
            tree.pids().filter_map(|pid| u32::try_from(pid).ok()).collect()
        })
    }
}

/// The variable in an agent's environment that says whose it is; the agent itself does not get it.
pub const OWNER: &str = "IDE_AGENT_OWNER";

pub(super) fn take_owner(command: &mut std::process::Command) -> Option<String> {
    let owner = (command.get_envs()).find_map(|(name, value)| (name == OWNER).then_some(value?.to_owned()))?;
    command.env_remove(OWNER);
    Some(owner.to_string_lossy().into_owned())
}

impl Supervisor {
    pub(super) fn own(&self, id: ProcessId, owner: &str) {
        let tree = self.register.0.locked().agent_trees.get(&id).cloned();
        if let Some(tree) = tree {
            tree.lock_repairing("the processes below an agent", |_| {}).owner = Some(owner.to_owned());
        }
    }

    /// The agents of which a process still runs.
    pub fn agents(&self) -> Vec<Held> {
        self.looked(|tree| (!tree.empty()).then(|| tree.held()))
    }

    /// The agent below which process `pid` runs, also where what started it has ended since.
    pub fn agent_above(&self, pid: u32) -> Option<Held> {
        self.looked(|tree| tree.holds(pid).then(|| tree.held())).pop()
    }

    /// What `look` finds in the agents' trees as they stand now.
    fn looked<T>(&self, look: impl Fn(&AgentTree) -> Option<T>) -> Vec<T> {
        let trees: Vec<_> = self.register.0.locked().agent_trees.values().cloned().collect();
        let found = trees.into_iter().filter_map(|tree| {
            let mut tree = tree.lock_repairing("the processes below an agent", |_| {});
            tree.refresh();
            look(&tree)
        });
        found.collect()
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    use super::*;
    use crate::Kind;

    #[test]
    fn a_process_is_known_by_the_agent_above_it_which_never_reads_whose_it_is() {
        let mut agent = Command::new("/bin/sh");
        agent
            .args(["-c", r#"sleep 60 & echo "$! ${IDE_AGENT_OWNER:-none}"; wait"#])
            .env(OWNER, "a thread")
            .stdin(Stdio::null())
            .stdout(Stdio::piped());
        let supervisor = Supervisor::new();
        let mut spawned = supervisor.spawn(agent, Kind::Agent, "agent").unwrap();
        let mut said = String::new();
        BufReader::new(spawned.stdout.take().unwrap())
            .read_line(&mut said)
            .unwrap();
        let (child, seen) = said.trim().split_once(' ').unwrap();
        assert_eq!(seen, "none");
        let held = Held {
            root: spawned.pid,
            owner: Some("a thread".into()),
        };
        assert_eq!(supervisor.agent_above(child.parse().unwrap()), Some(held.clone()));
        assert_eq!(supervisor.agents(), [held]);
        assert_eq!(supervisor.agent_above(std::process::id()), None);
        supervisor.shutdown(std::time::Duration::from_millis(200));
    }
}
