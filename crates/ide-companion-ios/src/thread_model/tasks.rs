//! A thread's background tasks as their sheet lists them: those that run, each of which can be stopped, then those that
//! ended.

use std::collections::HashSet;

use ide_companion::{Task, TaskKind, TaskState};
use splat_i18n::{t, tf};

use crate::words::lowercase_first;

/// What an update changes in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change {
    Nothing,
    /// Only the running tasks' durations moved on.
    Durations,
    All,
}

/// A task's row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) id: String,
    pub(crate) label: String,
    /// How it stands and for how long it ran.
    pub(crate) state: String,
    pub(crate) symbol: &'static str,
    pub(crate) ended: bool,
    /// It has a button to stop it.
    pub(crate) stops: bool,
}

#[derive(Debug, Default)]
pub(crate) struct TaskList {
    tasks: Vec<Task>,
    /// The tasks a stop was sent for that still run.
    stopping: HashSet<String>,
}

impl TaskList {
    pub(crate) fn new(tasks: Vec<Task>) -> TaskList {
        TaskList {
            tasks,
            stopping: HashSet::new(),
        }
    }

    /// Takes in `tasks` as the thread has them now.
    pub(crate) fn update(&mut self, tasks: Vec<Task>) -> Change {
        let before = self.stopping.len();
        self.stopping
            .retain(|id| tasks.iter().any(|task| task.id == *id && !task.state.ended()));
        if self.tasks != tasks || self.stopping.len() != before {
            self.tasks = tasks;
            Change::All
        } else if tasks.iter().any(|task| !task.state.ended()) {
            Change::Durations
        } else {
            Change::Nothing
        }
    }

    /// A stop for task `id` goes out.
    pub(crate) fn stop(&mut self, id: &str) {
        self.stopping.insert(id.to_owned());
    }

    /// The stop for task `id` did not get through, so its button comes back.
    pub(crate) fn not_stopped(&mut self, id: &str) {
        self.stopping.remove(id);
    }

    fn section(&self, section: usize) -> Option<(&'static str, Vec<&Task>)> {
        let (ended, running): (Vec<&Task>, Vec<&Task>) = self.tasks.iter().partition(|task| task.state.ended());
        ([(t("Laufend"), running), (t("Abgeschlossen"), ended)].into_iter())
            .filter(|(_, tasks)| !tasks.is_empty())
            .nth(section)
    }

    pub(crate) fn sections(&self) -> usize {
        (0..2).filter_map(|section| self.section(section)).count()
    }

    pub(crate) fn rows(&self, section: usize) -> usize {
        self.section(section).map_or(0, |(_, tasks)| tasks.len())
    }

    pub(crate) fn header(&self, section: usize) -> Option<String> {
        let (title, tasks) = self.section(section)?;
        Some(format!("{title} {}", tasks.len()))
    }

    /// Row `row` of section `section` at `now`, in milliseconds since 1970.
    pub(crate) fn row(&self, section: usize, row: usize, now: u64) -> Option<Shown> {
        let (_, tasks) = self.section(section)?;
        let task = tasks.get(row)?;
        let stopping = self.stopping.contains(&task.id);
        let ended = task.state.ended();
        let mut state = lowercase_first(if stopping {
            t("Wird gestoppt …")
        } else {
            state_text(task.state)
        });
        let until = task.ended.or_else(|| (!ended).then_some(now));
        if let Some((started, until)) = task.started.zip(until) {
            state = format!("{state} · {}", elapsed(until.saturating_sub(started) / 1000));
        }
        Some(Shown {
            id: task.id.clone(),
            label: task.label.clone(),
            state,
            symbol: symbol(task.kind),
            ended,
            stops: !ended && !stopping,
        })
    }
}

fn state_text(state: TaskState) -> &'static str {
    match state {
        TaskState::Pending => t("Wartet"),
        TaskState::Running => t("Läuft"),
        TaskState::Paused => t("Pausiert"),
        TaskState::Completed => t("Fertig"),
        TaskState::Failed => t("Fehlgeschlagen"),
        TaskState::Stopped => t("Gestoppt"),
    }
}

fn symbol(kind: TaskKind) -> &'static str {
    match kind {
        TaskKind::Shell => "apple.terminal",
        TaskKind::Monitor => "eye",
        TaskKind::Subagent => "person.2",
        TaskKind::Workflow => "flowchart",
        TaskKind::Other => "gearshape.2",
    }
}

/// `seconds` as the Mac's activity view shows a duration, such as `1 min 21 s`.
fn elapsed(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 => format!("{} min {} s", seconds / 60, seconds % 60),
        _ => format!("{} h {} min", seconds / 3600, seconds % 3600 / 60),
    }
}

/// What the thread's bar says about `tasks`: how many run, none when none does.
pub(crate) fn running(tasks: &[Task]) -> Option<String> {
    match tasks.iter().filter(|task| !task.state.ended()).count() {
        0 => None,
        1 => Some(t("Eine laufende Aufgabe").to_owned()),
        n => Some(tf("{} laufende Aufgaben", &[n.to_string().as_str()])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str, state: TaskState) -> Task {
        Task {
            id: id.into(),
            kind: TaskKind::Shell,
            label: format!("run {id}"),
            state,
            started: Some(10_000),
            ended: state.ended().then_some(91_000),
        }
    }

    #[test]
    fn running_tasks_come_first_and_only_they_can_be_stopped() {
        let list = TaskList::new(vec![task("a", TaskState::Completed), task("b", TaskState::Running)]);
        assert_eq!(
            (list.sections(), list.rows(0), list.rows(1), list.rows(2)),
            (2, 1, 1, 0)
        );
        assert_eq!(list.header(0).as_deref(), Some("Laufend 1"));
        let running = list.row(0, 0, 15_500).expect("the running task");
        assert_eq!((running.id.as_str(), running.state.as_str()), ("b", "läuft · 5 s"));
        assert!(running.stops && !running.ended);
        let ended = list.row(1, 0, 15_500).expect("the ended task");
        assert_eq!(ended.state, "fertig · 1 min 21 s");
        assert!(!ended.stops && ended.ended);
        assert_eq!(list.row(0, 1, 0), None);
        let done = TaskList::new(vec![task("a", TaskState::Failed)]);
        assert_eq!(
            (done.sections(), done.header(0).as_deref()),
            (1, Some("Abgeschlossen 1"))
        );
    }

    #[test]
    fn a_task_stops_once_and_can_be_stopped_again_only_after_a_failure() {
        let tasks = vec![task("b", TaskState::Running)];
        let mut list = TaskList::new(tasks.clone());
        let row = |list: &TaskList| list.row(0, 0, 10_000).expect("a row");
        list.stop("b");
        assert_eq!(row(&list).state, "wird gestoppt … · 0 s");
        assert!(!row(&list).stops);
        assert_eq!(list.update(tasks), Change::Durations, "it still stops");
        assert!(!row(&list).stops);
        list.not_stopped("b");
        assert!(row(&list).stops);
        list.stop("b");
        assert_eq!(list.update(vec![task("b", TaskState::Stopped)]), Change::All);
        assert_eq!(list.update(vec![task("b", TaskState::Stopped)]), Change::Nothing);
        assert!(list.stopping.is_empty());
    }

    #[test]
    fn a_task_without_times_says_only_how_it_stands() {
        let bare = Task {
            started: None,
            ..task("b", TaskState::Paused)
        };
        let list = TaskList::new(vec![bare]);
        assert_eq!(list.row(0, 0, 1).map(|row| row.state).as_deref(), Some("pausiert"));
    }

    #[test]
    fn durations_and_counts_read_as_on_the_mac() {
        assert_eq!(elapsed(59), "59 s");
        assert_eq!(elapsed(3600), "1 h 0 min");
        assert_eq!(running(&[task("a", TaskState::Completed)]), None);
        assert_eq!(
            running(&[task("a", TaskState::Running)]).as_deref(),
            Some("Eine laufende Aufgabe")
        );
        assert_eq!(
            running(&[task("a", TaskState::Running), task("b", TaskState::Pending)]).as_deref(),
            Some("2 laufende Aufgaben")
        );
    }
}
