//! Which of a session's work the lists of its head show, and how much of it runs.

use ide_thread::{BackgroundKind, TaskStatus, Thread};
use splat_i18n::t;

/// Which of a session's work a list shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    /// Its subagents and the background work that runs, as `/tasks` shows them.
    All,
    /// Its subagents, with the workflows that start them.
    Subagents,
    /// Its shell commands and monitors.
    Background,
}

impl Part {
    /// Whether a background item of `kind` is in the part's list.
    pub fn holds(self, kind: &BackgroundKind) -> bool {
        match self {
            Part::All => *kind != BackgroundKind::Subagent,
            Part::Subagents => *kind == BackgroundKind::Workflow,
            Part::Background => !matches!(kind, BackgroundKind::Subagent | BackgroundKind::Workflow),
        }
    }

    /// The title above the part's list.
    pub fn heading(self) -> &'static str {
        match self {
            Part::All => t("Aufgaben dieser Sitzung"),
            Part::Subagents => t("Subagenten dieser Sitzung"),
            Part::Background => t("Hintergrundprozesse dieser Sitzung"),
        }
    }
}

/// How many entries of a part run and how many ended, for the button in the session's head.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct Tally {
    /// What runs, without the housekeeping that activity indicators leave out.
    pub(crate) running: usize,
    pub(crate) ended: usize,
    pub(crate) listed: usize,
}

/// What the list of `part` of `thread` holds.
pub(crate) fn tally(thread: &Thread, part: Part) -> Tally {
    let mut tally = Tally::default();
    let mut count = |status: TaskStatus, ambient: bool| {
        tally.listed += 1;
        if status.is_final() {
            tally.ended += 1;
        } else if !ambient {
            tally.running += 1;
        }
    };
    if part != Part::Background {
        for sub in thread.subagents() {
            count(sub.status, false);
        }
    }
    for item in thread.background().iter().filter(|b| part.holds(&b.kind)) {
        count(item.status, item.ambient);
    }
    tally
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_thread::{BackgroundItem, OutputTail, SubagentPatch, ThreadId, Update};
    use std::time::UNIX_EPOCH;

    fn subagent(thread: &mut Thread, key: &str, status: TaskStatus) {
        thread.apply(Update::Subagent(SubagentPatch {
            status: Some(status),
            ..SubagentPatch::new(key, UNIX_EPOCH)
        }));
    }

    fn item(id: &str, kind: BackgroundKind, status: TaskStatus, ambient: bool) -> BackgroundItem {
        BackgroundItem {
            id: id.into(),
            kind,
            label: id.into(),
            status,
            started: None,
            ended: None,
            tool_call: None,
            parent: None,
            output: OutputTail::default(),
            is_backgrounded: true,
            ambient,
        }
    }

    fn thread() -> Thread {
        let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
        subagent(&mut thread, "a", TaskStatus::Running);
        subagent(&mut thread, "b", TaskStatus::Completed);
        thread.apply(Update::Background(vec![
            item("shell", BackgroundKind::Shell, TaskStatus::Running, false),
            item("watch", BackgroundKind::Monitor, TaskStatus::Running, true),
            item("flow", BackgroundKind::Workflow, TaskStatus::Failed, false),
            item("sub", BackgroundKind::Subagent, TaskStatus::Running, false),
        ]));
        thread
    }

    #[test]
    fn the_subagents_list_holds_the_subagents_and_their_workflows() {
        let tally = tally(&thread(), Part::Subagents);
        assert_eq!(
            tally,
            Tally {
                running: 1,
                ended: 2,
                listed: 3
            }
        );
    }

    #[test]
    fn the_background_list_holds_commands_and_counts_housekeeping_as_listed_but_not_running() {
        let tally = tally(&thread(), Part::Background);
        assert_eq!(
            tally,
            Tally {
                running: 1,
                ended: 0,
                listed: 2
            }
        );
    }

    #[test]
    fn the_overview_holds_everything_but_the_background_twins_of_subagents() {
        let tally = tally(&thread(), Part::All);
        assert_eq!(tally.listed, 5);
        assert_eq!((tally.running, tally.ended), (2, 2));
    }

    #[test]
    fn work_of_a_kind_the_agent_names_itself_counts_as_background() {
        let other = BackgroundKind::Other("cron".into());
        assert!(Part::Background.holds(&other));
        assert!(Part::All.holds(&other));
        assert!(!Part::Subagents.holds(&other));
    }
}
