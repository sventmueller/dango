//! What the CI list decides without AppKit: which run, job or item an action means, which rows stand open by
//! themselves, when a row's cell has to be built anew, and what its context menu offers.

use std::hash::{DefaultHasher, Hash, Hasher};

use ide_ci::{Item, Job, Run, State};
use splat_i18n::t;

use crate::model::{Key, PanelState, Tab, runs_workflows};

pub(crate) fn run(state: &PanelState, id: u64) -> Option<&Run> {
    state.runs.iter().find(|r| r.run.id == id).map(|r| &r.run)
}

pub(crate) fn job(state: &PanelState, run: u64, id: u64) -> Option<&Job> {
    let row = state.runs.iter().find(|r| r.run.id == run)?;
    row.jobs.iter().find(|j| j.id == id)
}

pub(crate) fn item(state: &PanelState, number: u64) -> Option<&Item> {
    state.items.iter().find(|i| i.number == number)
}

/// The run an action on `keys` means: the one of the first row that belongs to one, else the first run in `fallback`
/// or still running.
pub(crate) fn run_meant(state: &PanelState, keys: &[Key], fallback: State) -> Option<Run> {
    let picked = keys.iter().find_map(|key| match *key {
        Key::Run(id) | Key::Stage(id, _) | Key::Job(id, _) | Key::Step(id, _, _) => run(state, id),
        Key::Item(_) => None,
    });
    let fits = |r: &&Run| match fallback {
        State::Failed => r.state == State::Failed,
        State::Running => r.state.is_active(),
        _ => !r.state.is_active(),
    };
    picked.or_else(|| state.runs.iter().map(|r| &r.run).find(fits)).cloned()
}

/// The job an action on `keys` means.
pub(crate) fn job_meant(state: &PanelState, keys: &[Key]) -> Option<Job> {
    let found = keys.iter().find_map(|key| match *key {
        Key::Job(run, id) | Key::Step(run, id, _) => job(state, run, id),
        Key::Run(_) | Key::Stage(..) | Key::Item(_) => None,
    });
    found.cloned()
}

/// The merge request or issue an action on `keys` means.
pub(crate) fn item_meant(state: &PanelState, keys: &[Key]) -> Option<Item> {
    let found = keys.iter().find_map(|key| match *key {
        Key::Item(number) => item(state, number),
        _ => None,
    });
    found.cloned()
}

/// Whether the row of `key`, the `place`th below its parent, stands open: as the user left it, else the newest run and
/// the ones that failed or still run, and the stages that failed or run.
pub(crate) fn stands_open(state: &PanelState, key: &Key, place: usize) -> bool {
    state.chosen.get(key).copied().unwrap_or_else(|| match *key {
        Key::Run(id) => place == 0 || run(state, id).is_some_and(|r| r.state == State::Failed || r.state.is_active()),
        Key::Stage(run, stage) => state
            .stage(run, stage)
            .is_some_and(|(_, state)| matches!(state, State::Failed | State::Running)),
        Key::Job(..) | Key::Step(..) | Key::Item(_) => false,
    })
}

/// A hash of what the row of `key` shows apart from the times, which the clock keeps current in place; the cell stays
/// while this does.
pub(crate) fn look(state: &PanelState, key: &Key) -> Option<u64> {
    let mut hasher = DefaultHasher::new();
    match *key {
        Key::Run(id) => {
            let run = run(state, id)?;
            let dated = run.updated.or(run.created).is_some();
            (run.state, &run.name, run.number, &run.event, dated).hash(&mut hasher);
        }
        Key::Stage(run, index) => state.stage(run, index)?.hash(&mut hasher),
        Key::Job(run, id) => {
            let job = job(state, run, id)?;
            (job.state, &job.name, job.started.is_some()).hash(&mut hasher);
        }
        Key::Item(number) => {
            let item = item(state, number)?;
            let seen = (
                &item.title,
                &item.author,
                &item.branch,
                item.draft,
                item.updated.is_some(),
            );
            (seen, state.tab, runs_workflows(state)).hash(&mut hasher);
        }
        Key::Step(run, id, number) => {
            let step = job(state, run, id)?.steps.iter().find(|s| s.number == number)?;
            (step.number, &step.name, step.state).hash(&mut hasher);
        }
    }
    Some(hasher.finish())
}

/// What the context menu can do with a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    Rerun,
    RerunAll,
    Cancel,
    OpenWeb,
    CopyLink,
    TakeAsOrder,
    OpenLog,
    SendToAgent,
    RetryJob,
    StartJob,
}

/// A line of the context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Entry {
    Separator,
    Command {
        title: &'static str,
        command: Command,
        enabled: bool,
    },
}

fn entry(title: &'static str, command: Command, enabled: bool) -> Entry {
    Entry::Command {
        title,
        command,
        enabled,
    }
}

/// The context menu of the row of `key`; `takes_orders` says whether the folder has a Leitstand that takes an issue.
pub(crate) fn menu(state: &PanelState, key: Key, takes_orders: bool) -> Vec<Entry> {
    match key {
        Key::Run(id) | Key::Stage(id, _) => run_menu(state, id),
        Key::Job(run, job) | Key::Step(run, job, _) => job_menu(state, run, job),
        Key::Item(_) => {
            let mut entries = vec![
                entry(t("Im Browser öffnen"), Command::OpenWeb, true),
                entry(t("Link kopieren"), Command::CopyLink, true),
            ];
            if state.tab == Tab::Issues && takes_orders {
                entries.extend([
                    Entry::Separator,
                    entry(t("Als Auftrag übernehmen"), Command::TakeAsOrder, !state.busy),
                ]);
            }
            entries
        }
    }
}

fn run_menu(state: &PanelState, id: u64) -> Vec<Entry> {
    let ran = run(state, id).map_or(State::Neutral, |r| r.state);
    let free = !state.busy;
    let mut entries = vec![entry(
        t("Fehlgeschlagene Jobs neu starten"),
        Command::Rerun,
        ran == State::Failed && free,
    )];
    if runs_workflows(state) {
        entries.push(entry(
            t("Alle Jobs neu starten"),
            Command::RerunAll,
            !ran.is_active() && free,
        ));
    }
    entries.extend([
        entry(t("Lauf abbrechen …"), Command::Cancel, ran.is_active() && free),
        Entry::Separator,
        entry(t("Im Browser öffnen"), Command::OpenWeb, true),
    ]);
    entries
}

fn job_menu(state: &PanelState, run_id: u64, id: u64) -> Vec<Entry> {
    let did = job(state, run_id, id).map_or(State::Neutral, |j| j.state);
    let run_active = run(state, run_id).is_some_and(|r| r.state.is_active());
    let workflows = runs_workflows(state);
    let free = !state.busy;
    // GitHub, Forgejo and Gitea re-run a job only once its whole run has ended.
    let finished = matches!(did, State::Failed | State::Success | State::Cancelled) && !(workflows && run_active);
    let start = if workflows {
        t("Deployment freigeben")
    } else {
        t("Job starten")
    };
    vec![
        entry(t("Log öffnen"), Command::OpenLog, true),
        entry(t("An Agent senden"), Command::SendToAgent, did == State::Failed),
        Entry::Separator,
        entry(t("Job neu starten"), Command::RetryJob, finished && free),
        entry(start, Command::StartJob, did == State::Manual && free),
        Entry::Separator,
        entry(t("Im Browser öffnen"), Command::OpenWeb, true),
    ]
}

#[cfg(test)]
pub(crate) mod testing {
    use ide_ci::panel::RunRow;

    use super::*;

    fn run(id: u64, state: State) -> Run {
        Run {
            id,
            name: "CI".into(),
            state,
            url: String::new(),
            branch: None,
            sha: String::new(),
            event: None,
            number: id,
            created: None,
            updated: None,
        }
    }

    fn job(run: u64, id: u64, state: State) -> Job {
        Job {
            id,
            run,
            name: "test".into(),
            stage: None,
            state,
            url: String::new(),
            started: Some(1),
            finished: None,
            steps: Vec::new(),
        }
    }

    /// A panel on `remote` with a run that succeeded, one that runs with a running and a failed job, and one that
    /// failed.
    pub(crate) fn state_on(remote: &str) -> PanelState {
        let row = |run, jobs| RunRow {
            run,
            jobs,
            problem: None,
        };
        let mut state = PanelState::new();
        state.forge = Some(ide_ci::candidates(remote, &[]).remove(0));
        state.runs = vec![
            row(run(1, State::Success), Vec::new()),
            row(
                run(2, State::Running),
                vec![job(2, 20, State::Running), job(2, 21, State::Failed)],
            ),
            row(run(3, State::Failed), Vec::new()),
        ];
        state
    }

    pub(crate) fn state() -> PanelState {
        state_on("git@github.com:a/b.git")
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{state, state_on};
    use super::*;

    fn offers(entries: &[Entry], wanted: Command) -> Option<bool> {
        entries.iter().find_map(|entry| match entry {
            Entry::Command { command, enabled, .. } if *command == wanted => Some(*enabled),
            _ => None,
        })
    }

    #[test]
    fn an_action_means_the_run_of_its_row_and_else_the_first_that_fits() {
        let state = state();
        let id = |keys: &[Key], fallback| run_meant(&state, keys, fallback).map(|r| r.id);
        assert_eq!(id(&[Key::Item(9), Key::Job(2, 20)], State::Failed), Some(2));
        assert_eq!(id(&[], State::Failed), Some(3));
        assert_eq!(id(&[], State::Running), Some(2));
        assert_eq!(id(&[], State::Neutral), Some(1));
        assert_eq!(id(&[Key::Run(99)], State::Failed), Some(3), "a run gone since");
    }

    #[test]
    fn a_step_means_its_job_and_a_run_none() {
        let state = state();
        assert_eq!(job_meant(&state, &[Key::Step(2, 21, 1)]).map(|j| j.id), Some(21));
        assert_eq!(job_meant(&state, &[Key::Run(2), Key::Stage(2, 0)]), None);
        assert_eq!(item_meant(&state, &[Key::Run(2)]), None);
    }

    #[test]
    fn the_newest_failed_and_running_runs_stand_open_unless_the_user_closed_them() {
        let mut state = state();
        assert!(stands_open(&state, &Key::Run(1), 0));
        assert!(!stands_open(&state, &Key::Run(1), 1));
        assert!(stands_open(&state, &Key::Run(2), 1) && stands_open(&state, &Key::Run(3), 2));
        assert!(!stands_open(&state, &Key::Job(2, 20), 0));
        state.chosen.insert(Key::Run(3), false);
        state.chosen.insert(Key::Job(2, 20), true);
        assert!(!stands_open(&state, &Key::Run(3), 2) && stands_open(&state, &Key::Job(2, 20), 0));
    }

    #[test]
    fn a_job_starts_again_once_its_run_ended_where_workflows_run_and_at_once_on_gitlab() {
        let github = state();
        assert_eq!(
            offers(&menu(&github, Key::Job(2, 21), false), Command::RetryJob),
            Some(false)
        );
        let mut gitlab = state_on("https://gitlab.com/a/b.git");
        assert_eq!(
            offers(&menu(&gitlab, Key::Job(2, 21), false), Command::RetryJob),
            Some(true)
        );
        gitlab.busy = true;
        assert_eq!(
            offers(&menu(&gitlab, Key::Job(2, 21), false), Command::RetryJob),
            Some(false)
        );
    }

    #[test]
    fn a_runs_menu_cancels_what_runs_and_restarts_what_failed() {
        let state = state();
        let active = menu(&state, Key::Run(2), false);
        assert_eq!(offers(&active, Command::Cancel), Some(true));
        assert_eq!(offers(&active, Command::Rerun), Some(false));
        let failed = menu(&state, Key::Run(3), false);
        assert_eq!(offers(&failed, Command::Rerun), Some(true));
        assert_eq!(offers(&failed, Command::RerunAll), Some(true));
        let gitlab = state_on("https://gitlab.com/a/b.git");
        assert_eq!(offers(&menu(&gitlab, Key::Run(3), false), Command::RerunAll), None);
    }

    fn lines(state: &PanelState, key: Key) -> Vec<(&'static str, bool)> {
        menu(state, key, false)
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Command { title, enabled, .. } => Some((title, enabled)),
                Entry::Separator => None,
            })
            .collect()
    }

    #[test]
    fn a_run_can_be_started_again_as_a_whole_only_where_workflows_run() {
        assert_eq!(
            lines(&state(), Key::Run(3)),
            [
                ("Fehlgeschlagene Jobs neu starten", true),
                ("Alle Jobs neu starten", true),
                ("Lauf abbrechen …", false),
                ("Im Browser öffnen", true),
            ]
        );
        assert_eq!(
            lines(&state_on("https://gitlab.com/a/b.git"), Key::Run(2)),
            [
                ("Fehlgeschlagene Jobs neu starten", false),
                ("Lauf abbrechen …", true),
                ("Im Browser öffnen", true),
            ]
        );
    }

    #[test]
    fn a_finished_job_starts_again_and_only_a_waiting_one_is_approved_or_started() {
        let mut github = state();
        github.runs[2].jobs = github.runs[1].jobs.clone();
        assert_eq!(
            lines(&github, Key::Job(3, 21)),
            [
                ("Log öffnen", true),
                ("An Agent senden", true),
                ("Job neu starten", true),
                ("Deployment freigeben", false),
                ("Im Browser öffnen", true),
            ]
        );
        github.runs[1].jobs[0].state = State::Manual;
        assert!(lines(&github, Key::Job(2, 20)).contains(&("Deployment freigeben", true)));
        let mut gitlab = state_on("https://gitlab.com/a/b.git");
        gitlab.runs[1].jobs[0].state = State::Manual;
        assert_eq!(
            lines(&gitlab, Key::Job(2, 20)),
            [
                ("Log öffnen", true),
                ("An Agent senden", false),
                ("Job neu starten", false),
                ("Job starten", true),
                ("Im Browser öffnen", true),
            ]
        );
    }

    #[test]
    fn a_pull_requests_menu_opens_it_or_copies_its_link() {
        let mut state = state();
        state.tab = Tab::Changes;
        assert_eq!(
            lines(&state, Key::Item(31)),
            [("Im Browser öffnen", true), ("Link kopieren", true)]
        );
    }

    #[test]
    fn only_an_issue_becomes_an_order_and_only_where_one_is_taken() {
        let mut state = state();
        state.tab = Tab::Issues;
        assert_eq!(
            offers(&menu(&state, Key::Item(1), true), Command::TakeAsOrder),
            Some(true)
        );
        assert_eq!(offers(&menu(&state, Key::Item(1), false), Command::TakeAsOrder), None);
        state.tab = Tab::Changes;
        assert_eq!(offers(&menu(&state, Key::Item(1), true), Command::TakeAsOrder), None);
    }

    #[test]
    fn a_time_that_moved_on_keeps_the_cell_and_a_new_state_does_not() {
        let mut state = state();
        let before = look(&state, &Key::Job(2, 20));
        assert!(before.is_some());
        state.runs[1].jobs[0].started = Some(5);
        assert_eq!(look(&state, &Key::Job(2, 20)), before);
        state.runs[1].jobs[0].state = State::Success;
        assert_ne!(look(&state, &Key::Job(2, 20)), before);
        assert_eq!(look(&state, &Key::Job(2, 99)), None);
    }
}
