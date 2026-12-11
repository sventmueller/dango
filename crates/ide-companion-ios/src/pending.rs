//! Threads the iPhone asked a Mac to open, shown as rows of their own until the Mac lists the new thread.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use ide_companion::{Kind, Session, Status};

/// How long a row waits for its thread: a missed push leaves the command to the Mac's 30-second poll.
pub(crate) const PATIENCE: Duration = Duration::from_secs(75);

/// Where the ids of the rows start, so they never meet a Mac's session id.
pub(crate) const MARK: &str = "pending-";

struct Pending {
    id: String,
    title: String,
    agent: String,
    /// The agent threads the workspace had when the row was added.
    known: HashSet<String>,
    since: Instant,
}

/// The rows of one workspace's screen.
#[derive(Default)]
pub(crate) struct Placeholders {
    rows: Vec<Pending>,
    next: u64,
}

impl Placeholders {
    /// Adds a row titled `title` for a thread of `agent` while `sessions` are listed; gives its id.
    pub(crate) fn add(&mut self, title: &str, agent: &str, sessions: &[Session], now: Instant) -> String {
        self.next += 1;
        let id = format!("{MARK}{}", self.next);
        self.rows.push(Pending {
            id: id.clone(),
            title: title.to_owned(),
            agent: agent.to_owned(),
            known: threads(sessions).collect(),
            since: now,
        });
        id
    }

    /// Removes row `id`, as its command was not stored or the user dismissed it.
    pub(crate) fn remove(&mut self, id: &str) {
        self.rows.retain(|row| row.id != id);
    }

    /// Drops a row for each thread `sessions` list that its workspace did not have when the row was added, oldest
    /// row first.
    pub(crate) fn settle(&mut self, sessions: &[Session]) {
        let mut claimed = HashSet::new();
        self.rows.retain(|row| {
            let new = threads(sessions).find(|id| !row.known.contains(id) && !claimed.contains(id));
            match new {
                Some(id) => {
                    claimed.insert(id);
                    false
                }
                None => true,
            }
        });
    }

    /// The rows as sessions of `workspace`: running while they wait, failed once they waited too long.
    pub(crate) fn sessions(&self, workspace: &str, now: Instant) -> Vec<Session> {
        self.rows
            .iter()
            .map(|row| Session {
                id: row.id.clone(),
                workspace: workspace.to_owned(),
                kind: Kind::Agent,
                title: row.title.clone(),
                detail: String::new(),
                status: if now.duration_since(row.since) < PATIENCE {
                    Status::Running
                } else {
                    Status::Failed
                },
                agent: Some(row.agent.clone()),
                finished: 0,
            })
            .collect()
    }
}

fn threads(sessions: &[Session]) -> impl Iterator<Item = String> + '_ {
    sessions.iter().filter(|s| s.kind == Kind::Agent).map(|s| s.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(id: &str) -> Session {
        Session {
            id: id.into(),
            workspace: "w".into(),
            kind: Kind::Agent,
            title: "t".into(),
            detail: String::new(),
            status: Status::Idle,
            agent: Some("opencode".into()),
            finished: 0,
        }
    }

    #[test]
    fn a_row_waits_until_a_new_thread_arrives_and_fails_after_its_patience() {
        let start = Instant::now();
        let mut rows = Placeholders::default();
        rows.add("Fix the build", "opencode", &[thread("a")], start);
        rows.settle(&[thread("a")]);
        assert_eq!(rows.sessions("w", start)[0].status, Status::Running);
        assert_eq!(rows.sessions("w", start + PATIENCE)[0].status, Status::Failed);
        rows.settle(&[thread("a"), thread("b")]);
        assert!(rows.sessions("w", start).is_empty());
    }

    #[test]
    fn each_new_thread_takes_one_row_oldest_first() {
        let start = Instant::now();
        let mut rows = Placeholders::default();
        rows.add("first", "claude", &[], start);
        rows.add("second", "codex-acp", &[], start);
        rows.settle(&[thread("x")]);
        let left = rows.sessions("w", start);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].title, "second");
        assert!(left[0].id.starts_with(MARK));
        rows.remove(&left[0].id);
        assert!(rows.sessions("w", start).is_empty());
    }
}
