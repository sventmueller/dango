//! Threads the iPhone asked a Mac to open, shown as rows of their own until the Mac lists the new thread. A row hangs
//! on the command that opens its thread (E417): only once that command went out does a new thread of the row's agent
//! take its place. A server that keeps its tabs lists the tab of the new thread before its command is answered
//! (docs/phase-30.md, E442): the row then stands for that tab, opens it, and gives way once the command is answered.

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
    /// The id of the command that opens the thread, once it is sent.
    command: Option<String>,
    /// The session of the server tab the row stands for while its command is not answered yet.
    bound: Option<String>,
    /// The command was carried out.
    answered: bool,
    /// Why the thread was not opened, once that is known; the row then stays until the user decides.
    failure: Option<String>,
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
            command: None,
            bound: None,
            answered: false,
            failure: None,
        });
        id
    }

    /// Adds a row for command `command`, which waits in the outbox from an earlier run, titled `title`, for a thread of
    /// `agent` while `sessions` are listed, failed for the reason given if it can no longer go; none where a row has
    /// the command already. Gives the row's id.
    pub(crate) fn restore(
        &mut self,
        command: &str,
        (title, agent): (&str, &str),
        failure: Option<String>,
        sessions: &[Session],
    ) -> String {
        if let Some(row) = self.rows.iter().find(|row| row.command.as_deref() == Some(command)) {
            return row.id.clone();
        }
        let id = self.add(title, agent, sessions, Instant::now());
        self.sent(&id, command);
        self.fail(&id, failure);
        id
    }

    /// The row whose thread command `command` opens.
    pub(crate) fn of_command(&self, command: &str) -> Option<String> {
        let row = self.rows.iter().find(|row| row.command.as_deref() == Some(command))?;
        Some(row.id.clone())
    }

    /// The command that opens row `id`'s thread, once it went out.
    pub(crate) fn command(&self, id: &str) -> Option<String> {
        let row = self.rows.iter().find(|row| row.id == id)?;
        row.command.clone()
    }

    /// The command of row `id` and why it failed, once that is known.
    pub(crate) fn failure(&self, id: &str) -> Option<(String, String)> {
        let row = self.rows.iter().find(|row| row.id == id)?;
        Some((row.command.clone()?, row.failure.clone()?))
    }

    /// Row `id`'s thread was not opened, for reason `failure`.
    pub(crate) fn fail(&mut self, id: &str, failure: Option<String>) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.id == id) {
            row.failure = failure;
        }
    }

    /// Row `id`'s command was carried out, so the tab it stands for shows as itself from now on.
    pub(crate) fn answered(&mut self, id: &str) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.id == id) {
            row.answered = true;
        }
    }

    /// The session of the server tab row `id` stands for, once the server lists it.
    pub(crate) fn bound(&self, id: &str) -> Option<&str> {
        let row = self.rows.iter().find(|row| row.id == id)?;
        row.bound.as_deref()
    }

    /// The sessions rows stand for, which the list shows only as those rows.
    pub(crate) fn hidden(&self) -> HashSet<String> {
        self.rows.iter().filter_map(|row| row.bound.clone()).collect()
    }

    /// Row `id`'s thread is opened by command `command`, which goes out now.
    pub(crate) fn sent(&mut self, id: &str, command: &str) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.id == id) {
            row.command = Some(command.to_owned());
        }
    }

    /// Removes row `id`, as its command was not stored or the user dismissed it.
    pub(crate) fn remove(&mut self, id: &str) {
        self.rows.retain(|row| row.id != id);
    }

    /// Drops each row whose thread `sessions` list: the session that names the row's command, else, from a Mac or
    /// server that names none, a thread of the row's agent its workspace did not have when the row was added, oldest
    /// row first, once the row's command went out. A new server tab takes the row's place only once the command is
    /// answered; until then the row stands for it. Gives each row that found its session with that session's id.
    pub(crate) fn settle(&mut self, sessions: &[Session]) -> Vec<(String, String)> {
        let mut found = Vec::new();
        self.rows.retain(|row| {
            let named = (row.command.as_deref())
                .and_then(|command| sessions.iter().find(|s| s.command.as_deref() == Some(command)));
            match named {
                Some(session) => {
                    found.push((row.id.clone(), session.id.clone()));
                    false
                }
                None => !(row.answered && row.bound.is_some()) || row.failure.is_some(),
            }
        });
        let mut claimed: HashSet<String> = self.hidden();
        for row in &mut self.rows {
            if row.command.is_none() || row.bound.is_some() || row.failure.is_some() {
                continue;
            }
            let new = sessions.iter().find(|s| {
                s.kind == Kind::Agent
                    && s.command.is_none()
                    && s.agent.as_deref() == Some(row.agent.as_str())
                    && !row.known.contains(&s.id)
                    && !claimed.contains(&s.id)
            });
            let Some(new) = new else { continue };
            claimed.insert(new.id.clone());
            found.push((row.id.clone(), new.id.clone()));
            row.bound = Some(new.id.clone());
            if new.tab.is_none() {
                row.answered = true;
            }
        }
        self.rows.retain(|row| !(row.answered && row.bound.is_some()));
        found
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
                detail: row.failure.clone().unwrap_or_default(),
                status: if row.failure.is_none() && now.duration_since(row.since) < PATIENCE {
                    Status::Running
                } else {
                    Status::Failed
                },
                agent: Some(row.agent.clone()),
                finished: 0,
                thread: None,
                command: None,
                tab: None,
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
            thread: None,
            command: None,
            tab: None,
        }
    }

    #[test]
    fn a_row_waits_until_a_new_thread_arrives_and_fails_after_its_patience() {
        let start = Instant::now();
        let mut rows = Placeholders::default();
        let row = rows.add("Fix the build", "opencode", &[thread("a")], start);
        rows.settle(&[thread("a"), thread("b")]);
        assert_eq!(rows.sessions("w", start).len(), 1, "no command went out yet");
        rows.sent(&row, "c-1");
        rows.settle(&[thread("a")]);
        assert_eq!(rows.sessions("w", start)[0].status, Status::Running);
        assert_eq!(rows.sessions("w", start + PATIENCE)[0].status, Status::Failed);
        rows.settle(&[thread("a"), thread("b")]);
        assert!(rows.sessions("w", start).is_empty());
    }

    #[test]
    fn a_session_that_names_a_command_takes_only_that_commands_row() {
        let start = Instant::now();
        let mut rows = Placeholders::default();
        let first = rows.add("first", "opencode", &[], start);
        let second = rows.add("second", "opencode", &[], start);
        rows.sent(&first, "c-1");
        rows.sent(&second, "c-2");
        let named = Session {
            command: Some("c-2".into()),
            ..thread("y")
        };
        rows.settle(std::slice::from_ref(&named));
        let left = rows.sessions("w", start);
        assert_eq!(left.len(), 1, "the named session is not the older row's");
        assert_eq!(left[0].title, "first");
        let other = Session {
            command: Some("c-9".into()),
            ..thread("z")
        };
        rows.settle(&[named, other]);
        assert_eq!(
            rows.sessions("w", start).len(),
            1,
            "a session another command opened takes no row"
        );
    }

    #[test]
    fn each_new_thread_takes_one_row_oldest_first() {
        let start = Instant::now();
        let mut rows = Placeholders::default();
        let first = rows.add("first", "opencode", &[], start);
        let second = rows.add("second", "opencode", &[], start);
        let third = rows.add("third", "codex-acp", &[], start);
        for (row, command) in [(&first, "c-1"), (&second, "c-2"), (&third, "c-3")] {
            rows.sent(row, command);
        }
        rows.settle(&[thread("x")]);
        let left = rows.sessions("w", start);
        assert_eq!(left.len(), 2, "a thread of another agent is not the third row's");
        assert_eq!(left[0].title, "second");
        assert!(left[0].id.starts_with(MARK));
        rows.remove(&left[0].id);
        rows.remove(&left[1].id);
        assert!(rows.sessions("w", start).is_empty());
    }

    #[test]
    fn a_row_restored_from_the_outbox_stays_failed_until_the_user_decides() {
        let start = Instant::now();
        let mut rows = Placeholders::default();
        let waits = rows.restore("c-1", ("Fix it", "opencode"), None, &[thread("a")]);
        assert_eq!(
            rows.restore("c-1", ("Fix it", "opencode"), None, &[]),
            waits,
            "one row per command"
        );
        let refused = rows.restore("c-2", ("Other", "opencode"), Some("no agent".into()), &[thread("a")]);
        assert_eq!(rows.of_command("c-2"), Some(refused.clone()));
        assert_eq!(rows.command(&waits).as_deref(), Some("c-1"));
        rows.settle(&[thread("a")]);
        let shown = rows.sessions("w", start);
        assert_eq!(shown.len(), 2, "an existing thread takes no restored row");
        assert_eq!(
            (shown[1].status, shown[1].detail.as_str()),
            (Status::Failed, "no agent")
        );
        assert_eq!(rows.failure(&refused), Some(("c-2".into(), "no agent".into())));
        rows.settle(&[thread("a"), thread("b"), thread("c")]);
        assert_eq!(
            rows.sessions("w", start).len(),
            1,
            "a new thread takes the waiting row, not the failed one"
        );
        assert_eq!(rows.sessions("w", start)[0].id, refused);
    }

    fn tab(id: &str, tab: &str) -> Session {
        Session {
            tab: Some(tab.into()),
            ..thread(id)
        }
    }

    #[test]
    fn a_new_server_tab_is_the_rows_until_its_command_is_answered() {
        let start = Instant::now();
        let mut rows = Placeholders::default();
        let row = rows.add("Fix the build", "opencode", &[tab("m-x1", "1")], start);
        rows.sent(&row, "c-1");
        let listed = [tab("m-x1", "1"), tab("m-x2", "2")];
        assert_eq!(rows.settle(&listed), vec![(row.clone(), "m-x2".to_owned())]);
        assert_eq!(rows.bound(&row), Some("m-x2"));
        assert_eq!(rows.hidden(), HashSet::from(["m-x2".to_owned()]));
        assert_eq!(rows.sessions("w", start).len(), 1, "the row stands for the tab");
        assert!(rows.settle(&listed).is_empty(), "found once");
        assert_eq!(rows.sessions("w", start).len(), 1);
        rows.answered(&row);
        rows.settle(&listed);
        assert!(rows.sessions("w", start).is_empty());
        assert!(rows.hidden().is_empty());
    }

    #[test]
    fn a_tab_that_names_the_command_takes_the_row_at_once() {
        let start = Instant::now();
        let mut rows = Placeholders::default();
        let row = rows.add("t", "opencode", &[], start);
        rows.sent(&row, "c-1");
        rows.settle(&[tab("m-x2", "2")]);
        let named = Session {
            command: Some("c-1".into()),
            ..tab("m-x2", "2")
        };
        assert_eq!(rows.settle(&[named]), vec![(row, "m-x2".to_owned())]);
        assert!(rows.sessions("w", start).is_empty());
    }

    #[test]
    fn a_row_answered_before_its_tab_is_listed_gives_way_to_it() {
        let start = Instant::now();
        let mut rows = Placeholders::default();
        let first = rows.add("first", "opencode", &[], start);
        let second = rows.add("second", "opencode", &[], start);
        rows.sent(&first, "c-1");
        rows.sent(&second, "c-2");
        rows.answered(&first);
        let found = rows.settle(&[tab("m-x5", "5"), tab("m-x6", "6")]);
        assert_eq!(
            found,
            vec![(first, "m-x5".to_owned()), (second.clone(), "m-x6".to_owned())],
            "each tab is one row's, oldest first"
        );
        let left = rows.sessions("w", start);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, second);
        assert_eq!(rows.hidden(), HashSet::from(["m-x6".to_owned()]));
    }
}
