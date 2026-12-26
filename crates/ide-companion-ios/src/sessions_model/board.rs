//! The rows of a workspace's screen: its project's, the sessions its server lists and the threads asked for that it
//! does not list yet, with what a tap on each opens.

use std::collections::HashSet;
use std::time::Instant;

use ide_companion::deliver::Delivery;
use ide_companion::outbox::Entry;
use ide_companion::{CiSummary, Kind, Session, Source, Status, Workspace, sections};
use splat_i18n::tf;

use super::copy::Copy;
use super::project::{self, Place};
use super::rows::{awaited_line, line, opens_at};
use super::unopened::{place, why_not};
use crate::pending::{MARK, Placeholders};
use crate::tab_state::{self, Standing};

/// The project's section comes first, the sessions' sections after it.
pub(crate) const PROJECT: usize = 0;

/// What the table has to load again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Redraw {
    Nothing,
    /// These rows, by section and row.
    Rows(Vec<(usize, usize)>),
    Everything,
}

/// What a newer listing changed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Update {
    pub(crate) redraw: Redraw,
    /// The working copy changed, so the header shows it and asks the Mac again.
    pub(crate) copy: bool,
    /// The thread of the row the user tapped while it waited.
    pub(crate) open: Option<Session>,
}

/// What a tap on a session's row does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Tap {
    Open(Session),
    /// The thread of this row was not opened, which the tap explains.
    Unopened(String),
    /// Nothing starts in the session's folder, which the tap explains.
    Locked(Session),
}

/// What an answer of the deliverer did to the rows.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Heard {
    Nothing,
    /// The thread of this row was opened.
    Opened(String),
    /// The thread of this row was not, for the reason the row has now.
    Unopened(String),
}

pub(crate) struct Board {
    /// The workspace's id.
    workspace: String,
    /// The workspace starts new work, so its server tabs are not locked.
    runs: bool,
    /// The sessions the server lists.
    listed: Vec<Session>,
    /// Threads asked for that it does not list yet.
    pending: Placeholders,
    /// The row of a thread asked for that the user tapped, which opens once its thread is there.
    wanted: Option<String>,
    /// Sessions the user ended, hidden while the server still lists them.
    ended: HashSet<String>,
    sections: Vec<(Kind, Vec<Session>)>,
    project: Vec<project::Row>,
    ci: Option<CiSummary>,
    pub(crate) copy: Copy,
}

impl Board {
    pub(crate) fn new(workspace: &Workspace, listed: Vec<Session>) -> Board {
        Board {
            workspace: workspace.id.clone(),
            runs: workspace.runs(),
            sections: sections(&listed),
            listed,
            pending: Placeholders::default(),
            wanted: None,
            ended: HashSet::new(),
            project: project::rows(workspace),
            ci: workspace.ci.clone(),
            copy: Copy::new(workspace.git.clone()),
        }
    }

    /// Takes the workspace's sessions as `source` has them; a thread asked for that arrived replaces its row.
    pub(crate) fn update(&mut self, source: &dyn Source, now: Instant) -> Update {
        let listed = source.sessions(&self.workspace);
        let mut copy = false;
        let mut project_before = None;
        // A server that does not answer leaves its workspace out, whose project stays as it was.
        if let Some(workspace) = source.workspaces().into_iter().find(|w| w.id == self.workspace) {
            self.runs = workspace.runs();
            copy = self.copy.listed(workspace.git.as_ref());
            if copy || self.ci != workspace.ci {
                self.ci.clone_from(&workspace.ci);
                let before = std::mem::replace(&mut self.project, project::rows(&workspace));
                project_before = Some(before.len());
            }
        }
        let found = self.pending.settle(&listed);
        self.ended.retain(|id| listed.iter().any(|session| session.id == *id));
        self.listed = listed;
        Update {
            redraw: self.redrawn(project_before, now),
            copy,
            open: self.take_wanted(&found),
        }
    }

    /// Makes the sessions' sections anew, as after time passed.
    pub(crate) fn redraw(&mut self, now: Instant) -> Redraw {
        self.redrawn(None, now)
    }

    /// `project_before` is the project section's former row count when its rows were made anew.
    fn redrawn(&mut self, project_before: Option<usize>, now: Instant) -> Redraw {
        let hidden = self.pending.hidden();
        let mut all: Vec<Session> = (self.listed.iter())
            .filter(|session| !self.ended.contains(&session.id) && !hidden.contains(&session.id))
            .cloned()
            .collect();
        all.extend(self.pending.sessions(&self.workspace, now));
        let old = std::mem::replace(&mut self.sections, sections(&all));
        if project_before.is_some_and(|before| before != self.project.len()) {
            return Redraw::Everything;
        }
        let Some(mut changed) = changed_rows(&old, &self.sections) else {
            return Redraw::Everything;
        };
        if project_before.is_some() {
            changed.extend((0..self.project.len()).map(|row| (PROJECT, row)));
        }
        if changed.is_empty() {
            Redraw::Nothing
        } else {
            Redraw::Rows(changed)
        }
    }

    pub(crate) fn sections(&self) -> usize {
        self.sections.len() + 1
    }

    pub(crate) fn rows(&self, section: usize) -> usize {
        if section == PROJECT {
            return self.project.len();
        }
        self.section(section).map_or(0, |(_, sessions)| sessions.len())
    }

    /// The kind of the sessions in `section`; `None` for the project's.
    pub(crate) fn kind(&self, section: usize) -> Option<Kind> {
        self.section(section).map(|(kind, _)| *kind)
    }

    fn section(&self, section: usize) -> Option<&(Kind, Vec<Session>)> {
        self.sections.get(section.checked_sub(1)?)
    }

    pub(crate) fn project(&self, row: usize) -> Option<&project::Row> {
        self.project.get(row)
    }

    pub(crate) fn session(&self, section: usize, row: usize) -> Option<&Session> {
        self.section(section)?.1.get(row)
    }

    /// The second line of `session`'s row in a workspace on `server` or on the Mac itself, and whether the row opens a
    /// screen.
    pub(crate) fn line(&self, session: &Session, server: Option<&str>) -> (String, bool) {
        if session.id.starts_with(MARK) {
            return (
                awaited_line(session.status, server),
                self.pending.bound(&session.id).is_some(),
            );
        }
        let standing = tab_state::of(session, self.runs);
        (line(session, standing), opens_at(session, standing))
    }

    /// What a tap on `session`'s row does; the row of a thread still on its way opens it once it is there.
    pub(crate) fn tap(&mut self, session: &Session) -> Option<Tap> {
        if !session.id.starts_with(MARK) {
            return match tab_state::of(session, self.runs) {
                Standing::Locked => Some(Tap::Locked(session.clone())),
                standing => opens_at(session, standing).then(|| Tap::Open(session.clone())),
            };
        }
        if session.status == Status::Failed {
            return Some(Tap::Unopened(session.id.clone()));
        }
        let bound = (self.pending.bound(&session.id)).and_then(|id| self.listed(id).cloned());
        if bound.is_none() {
            self.wanted = Some(session.id.clone());
        }
        bound.map(Tap::Open)
    }

    /// The thread of the row the user tapped while it waited, once `found` names its session.
    fn take_wanted(&mut self, found: &[(String, String)]) -> Option<Session> {
        let (_, id) = found.iter().find(|(row, _)| Some(row) == self.wanted.as_ref())?;
        self.wanted = None;
        self.listed(id).cloned()
    }

    fn listed(&self, id: &str) -> Option<&Session> {
        self.listed.iter().find(|session| session.id == id)
    }

    /// The session a path names, among those that show.
    pub(crate) fn shown(&self, id: &str) -> Option<&Session> {
        (self.sections.iter().flat_map(|(_, sessions)| sessions)).find(|session| session.id == id)
    }

    /// The place of the project a path names.
    pub(crate) fn place(&self, name: &str) -> Option<Place> {
        project::named(&self.project, name)
    }

    /// The ids of the sessions the server lists.
    pub(crate) fn ids(&self) -> HashSet<String> {
        self.listed.iter().map(|session| session.id.clone()).collect()
    }

    pub(crate) fn runs(&self) -> bool {
        self.runs
    }

    /// The command that opens thread `session` was not answered yet, so the thread still starts.
    pub(crate) fn starts(&self, session: &str) -> bool {
        self.pending.hidden().contains(session)
    }

    /// The command that runs in terminal `session`.
    pub(crate) fn command_in(&self, session: &str) -> Option<String> {
        self.listed(session)?.running_command().map(str::to_owned)
    }

    /// Hides session `id`, which the server is to end.
    pub(crate) fn end(&mut self, id: &str) {
        self.ended.insert(id.to_owned());
    }

    /// The server did not end session `id`, so its row comes back.
    pub(crate) fn not_ended(&mut self, id: &str) {
        self.ended.remove(id);
    }

    /// A thread of `agent` titled `title` was asked for: its row shows until the server lists it; gives the row's id.
    pub(crate) fn ask(&mut self, title: &str, agent: &str, now: Instant) -> String {
        self.pending.add(title, agent, &self.listed, now)
    }

    /// Row `row`'s thread is opened by command `command`, which goes out now.
    pub(crate) fn sent(&mut self, row: &str, command: &str) {
        self.pending.sent(row, command);
    }

    /// Row `row` goes: its command was not stored, or the user tapped it after it failed.
    pub(crate) fn not_opened(&mut self, row: &str) {
        self.pending.remove(row);
        if self.wanted.as_deref() == Some(row) {
            self.wanted = None;
        }
    }

    /// Row `row`'s command was carried out, so the tab it stood for shows as itself; gives the thread to open, where the
    /// user tapped the row.
    pub(crate) fn opened(&mut self, row: &str) -> Option<Session> {
        self.pending.answered(row);
        let found = self.pending.settle(&self.listed);
        self.take_wanted(&found)
    }

    /// The command that opens row `row`'s thread.
    pub(crate) fn command(&self, row: &str) -> Option<String> {
        self.pending.command(row)
    }

    /// The command of row `row` and why it failed.
    pub(crate) fn failure(&self, row: &str) -> Option<(String, String)> {
        self.pending.failure(row)
    }

    /// Row `row`'s command goes again.
    pub(crate) fn again(&mut self, row: &str) {
        self.pending.fail(row, None);
    }

    /// The row of the new thread of `entry`, titled `title`, restored at `now` where the list has neither it nor the thread it
    /// opened, or of the prompt of `entry` to a tab closed elsewhere; with whether it can no longer go.
    pub(crate) fn restore(&mut self, entry: &Entry, title: &str, now: f64) -> Option<(String, bool)> {
        let (workspace, agent) = place(entry)?;
        let id = &entry.command.id;
        let opened = (self.listed.iter()).any(|session| session.command.as_deref() == Some(id));
        if opened || workspace != self.workspace {
            return None;
        }
        let failure = why_not(entry, now);
        let failed = failure.is_some();
        Some((self.pending.restore(id, (title, agent), failure, &self.listed), failed))
    }

    /// Takes what the deliverer heard of command `id` at `now`; `entry` is what the outbox holds of a refused one, whose
    /// row is restored with `title` where it has none.
    pub(crate) fn heard(&mut self, id: &str, outcome: &Delivery, entry: Option<(&Entry, &str)>, now: f64) -> Heard {
        let row = self.pending.of_command(id);
        match outcome {
            Delivery::Delivered => row.map_or(Heard::Nothing, Heard::Opened),
            Delivery::Refused(why) => {
                let entry = entry.filter(|(entry, _)| place(entry).is_some_and(|(at, _)| at == self.workspace));
                let restored = || entry.and_then(|(entry, title)| Some(self.restore(entry, title, now)?.0));
                let Some(row) = row.or_else(restored) else {
                    return Heard::Nothing;
                };
                let why =
                    (entry.and_then(|(entry, _)| why_not(entry, now))).unwrap_or_else(|| tf("Abgelehnt: {}", &[why]));
                self.pending.fail(&row, Some(why));
                Heard::Unopened(row)
            }
            Delivery::Sending | Delivery::Unclear | Delivery::Lost(_) => Heard::Nothing,
        }
    }

    /// A tap on row `row`, which failed, while the outbox holds `entry` for it: whether the user decides what becomes of
    /// its prompt; a row that only waited too long goes, as its command may still open the thread.
    pub(crate) fn explain(&mut self, row: &str, entry: Option<&Entry>, now: f64) -> bool {
        match entry.and_then(|entry| why_not(entry, now)) {
            Some(why) => {
                self.pending.fail(row, Some(why));
                true
            }
            None => {
                self.not_opened(row);
                false
            }
        }
    }
}

/// The rows of the sessions' sections that differ between `old` and `new`, by table section and row; `None` when
/// the sections or their lengths differ, which needs the whole table again.
fn changed_rows(old: &[(Kind, Vec<Session>)], new: &[(Kind, Vec<Session>)]) -> Option<Vec<(usize, usize)>> {
    let lengths = |sections: &[(Kind, Vec<Session>)]| -> Vec<(Kind, usize)> {
        sections.iter().map(|(kind, rows)| (*kind, rows.len())).collect()
    };
    if lengths(old) != lengths(new) {
        return None;
    }
    let changed = (old.iter().zip(new).enumerate()).flat_map(|(n, ((_, old), (_, new)))| {
        (0..new.len())
            .filter(|&row| old[row] != new[row])
            .map(move |row| (n + 1, row))
    });
    Some(changed.collect())
}

#[cfg(test)]
mod tests;
