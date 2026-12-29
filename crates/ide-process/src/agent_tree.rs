//! Tracks the descendants of a supervised agent across process-group and session boundaries.

use std::collections::HashMap;

use ide_core::system;
use rustix::process::{Pid, Signal};

use crate::file_watch::{self, Member};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Birth(u64);

fn process(pid: u32) -> Option<(Birth, system::Status)> {
    system::status(pid)
        .filter(|status| !status.zombie)
        .map(|status| (Birth(status.started), status))
}

/// The agent below which a process runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    /// The number of the agent's own process.
    pub root: u32,
    /// Whose agent it is, as its [`crate::OWNER`] said.
    pub owner: Option<String>,
}

pub(super) struct AgentTree {
    root: u32,
    root_birth: Birth,
    descendants: HashMap<u32, Birth>,
    /// Whose agent it is, as [`crate::OWNER`] said.
    pub(super) owner: Option<String>,
}

impl AgentTree {
    pub(super) fn new(root: u32) -> Option<Self> {
        Some(Self {
            root,
            root_birth: process(root)?.0,
            descendants: HashMap::new(),
            owner: None,
        })
    }

    /// Remembers live descendants even if their parent later exits and they are reparented; each process is asked for
    /// its children anew, so also one started meanwhile is found.
    pub(super) fn refresh(&mut self) {
        self.refresh_by(system::children);
    }

    /// [`AgentTree::refresh`] with the children `processes` knows, whose reading several trees share.
    pub(super) fn refresh_from(&mut self, processes: &system::Processes) {
        self.refresh_by(|pid| processes.children(pid));
    }

    fn refresh_by(&mut self, children: impl Fn(u32) -> Vec<u32>) {
        self.descendants
            .retain(|pid, birth| process(*pid).is_some_and(|(seen, _)| seen == *birth));
        let mut parents: Vec<_> = self.descendants.iter().map(|(&pid, &birth)| (pid, birth)).collect();
        parents.push((self.root, self.root_birth));
        while let Some((pid, birth)) = parents.pop() {
            if !process(pid).is_some_and(|(seen, _)| seen == birth) {
                continue;
            }
            for child in children(pid) {
                if let Some((born, info)) = process(child)
                    && info.parent == pid
                    && self.descendants.insert(child, born) != Some(born)
                {
                    parents.push((child, born));
                }
            }
        }
    }

    pub(super) fn pids(&self) -> impl Iterator<Item = i32> + '_ {
        self.descendants.keys().filter_map(|&pid| i32::try_from(pid).ok())
    }

    pub(super) fn holds(&self, pid: u32) -> bool {
        pid == self.root || self.descendants.contains_key(&pid)
    }

    pub(super) fn held(&self) -> Held {
        Held {
            root: self.root,
            owner: self.owner.clone(),
        }
    }

    pub(super) fn empty(&self) -> bool {
        self.descendants.is_empty() && !process(self.root).is_some_and(|(birth, _)| birth == self.root_birth)
    }

    /// A command or a separately grouped worker may still be active while the agent reports Idle; the file watcher
    /// its git keeps is none of them.
    pub(super) fn has_work(&mut self) -> bool {
        self.refresh_from(&system::Processes::now());
        let members: Vec<Member> = (self.descendants.iter())
            .filter_map(|(&pid, &birth)| {
                let (_, info) = process(pid).filter(|(seen, _)| *seen == birth)?;
                Some(Member {
                    pid,
                    parent: info.parent,
                    group: info.group,
                    name: i32::try_from(pid).ok().and_then(system::name).unwrap_or_default(),
                })
            })
            .collect();
        let mut buffer = Vec::new();
        file_watch::works(self.root, &members, |pid| {
            system::arguments(i32::try_from(pid).ok()?, &mut buffer)
        })
    }

    pub(super) fn signal(&mut self, signal: i32, groups: &[i32]) {
        self.refresh();
        let Some(signal) = Signal::from_named_raw(signal) else {
            return;
        };
        for (&pid, &birth) in &self.descendants {
            if let Some(target) = i32::try_from(pid).ok().and_then(Pid::from_raw)
                && process(pid).is_some_and(|(seen, info)| {
                    seen == birth && !i32::try_from(info.group).is_ok_and(|group| groups.contains(&group))
                })
            {
                let _ = rustix::process::kill_process(target, signal);
            }
        }
    }
}

#[cfg(all(test, target_vendor = "apple"))]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    use std::time::Duration;

    use super::*;
    use crate::{Kind, Supervisor};

    /// The shells Claude Code starts its git's file watcher behind.
    const WATCHED: &str =
        r#"exec 3<&0; "$@" & watcher=$!; (read -r _ <&3; kill 0) & stopper=$!; wait $watcher; kill $stopper"#;

    #[test]
    fn an_agent_with_only_its_gits_file_watcher_rests_and_takes_the_watcher_with_it() {
        let dir = ide_core::testing::Scratch::new("agent-file-watch");
        let made = Command::new("git")
            .args(["init", "-q"])
            .current_dir(dir.path())
            .status();
        assert!(made.is_ok_and(|status| status.success()), "git makes a repository");
        let mut agent = Command::new("/bin/sh");
        agent
            .args(["-c", r#"set -m; /bin/sh -c "$0" sh "$@" 2>&1 & wait"#, WATCHED, "git"])
            .args(["-c", "fsmonitor.announceStartup=true", "--literal-pathspecs"])
            .args(["fsmonitor--daemon", "run"])
            .current_dir(dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let supervisor = Supervisor::new();
        let mut spawned = supervisor.spawn(agent, Kind::Agent, "agent").unwrap();
        let mut said = String::new();
        BufReader::new(spawned.stdout.take().unwrap())
            .read_line(&mut said)
            .unwrap();
        assert!(said.contains("fsmonitor-daemon"), "the watcher runs: {said}");
        let mut tree = AgentTree::new(spawned.pid).unwrap();
        tree.refresh();
        let watchers: Vec<u32> = tree.descendants.keys().copied().collect();
        let named = |pid: &u32| i32::try_from(*pid).ok().and_then(system::name);
        assert!(watchers.iter().any(|pid| named(pid).as_deref() == Some("git")));
        let work = supervisor.agent_has_work(spawned.id);
        supervisor.shutdown(Duration::from_secs(5));
        assert!(!work, "the file watcher and its shells are no work (E452)");
        assert!(
            watchers.iter().all(|&pid| process(pid).is_none()),
            "they end with the agent"
        );
    }
}
