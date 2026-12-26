//! What the user does with a commit, in the graph and in the history of a file: copying what names it, starting a branch
//! or setting a tag at it, and picking or reverting it on the current branch (E570).

use std::path::Path;

use ide_git::{Commit, CommitId, Picked, Tagged};
use objc2::runtime::Sel;
use objc2::sel;
use splat_i18n::{t, tf};

use super::model::{State, Task};
use super::panel::GitPanel;
use super::text::Problem;
use super::{link, sheets, work};
use ide_ui_common::workspace_host::Workspace;

/// The menu of a commit.
pub(crate) fn entries() -> Vec<(&'static str, Option<Sel>)> {
    vec![
        (t("Commit-ID kopieren"), Some(sel!(ideGitCopyHash:))),
        (t("Commit-Nachricht kopieren"), Some(sel!(ideGitCopyMessage:))),
        (t("Link zum Commit kopieren"), Some(sel!(ideGitCopyLink:))),
        ("", None),
        (t("Branch hier anlegen …"), Some(sel!(ideGitBranchHere:))),
        (t("Tag hier anlegen …"), Some(sel!(ideGitTagHere:))),
        ("", None),
        (t("Cherry-Pick"), Some(sel!(ideGitCherryPick:))),
        (t("Revert"), Some(sel!(ideGitRevert:))),
    ]
}

/// The menu of `commit` without what does not suit it, for VoiceOver, whose actions cannot be greyed out.
pub(crate) fn fitting(commit: &Commit, in_head: bool) -> Vec<(&'static str, Option<Sel>)> {
    let mut entries = entries();
    entries.retain(|(_, action)| action.is_none_or(|action| fits(action, commit, in_head)));
    entries
}

/// Whether `action` suits `commit`, which the current branch contains if `in_head`: nothing picks what is there already,
/// and git picks and reverts a merge only with a parent to compare it with.
fn fits(action: Sel, commit: &Commit, in_head: bool) -> bool {
    let merge = commit.parents.len() > 1;
    if action == sel!(ideGitCherryPick:) {
        !merge && !in_head
    } else if action == sel!(ideGitRevert:) {
        !merge
    } else {
        true
    }
}

/// Whether `action` is one of a commit's menu.
pub(crate) fn is_one(action: Sel) -> bool {
    entries().iter().any(|(_, theirs)| *theirs == Some(action))
}

/// Whether `action` changes the repository.
pub(crate) fn changes(action: Sel) -> bool {
    commits(action) || [sel!(ideGitBranchHere:), sel!(ideGitTagHere:)].contains(&action)
}

fn commits(action: Sel) -> bool {
    [sel!(ideGitCherryPick:), sel!(ideGitRevert:)].contains(&action)
}

/// Whether `action` can run now on `commit` in the repository of `state`; one that changes it waits for what runs, and
/// one that commits also for a merge, rebase or stash apply that stopped at conflicts.
pub(crate) fn can(state: &State, action: Sel, commit: &Commit, in_head: bool) -> bool {
    let waits = state.operation.is_some() || state.stash_apply.is_some();
    fits(action, commit, in_head) && (!changes(action) || state.is_free()) && !(commits(action) && waits)
}

/// Copies what `action` names of `commit`, one of the repository at `root`; whether `action` is such a copy.
pub(crate) fn copy(workspace: Option<Workspace>, root: &Path, action: Sel, commit: &Commit) -> bool {
    if action == sel!(ideGitCopyHash:) {
        link::put_on_clipboard(commit.hash.as_str());
    } else if action == sel!(ideGitCopyMessage:) {
        let message = if commit.body.is_empty() {
            commit.subject.clone()
        } else {
            format!("{}\n\n{}", commit.subject, commit.body)
        };
        link::put_on_clipboard(&message);
    } else if action == sel!(ideGitCopyLink:) {
        if let Some(workspace) = workspace {
            link::copy_commit_link(workspace, root, commit.hash.clone());
        }
    } else {
        return false;
    }
    true
}

/// Runs `action`, which changes the repository of `panel`, at `commit`; what it meets shows in the panel.
pub(crate) fn run(panel: &GitPanel, action: Sel, commit: &Commit) {
    if action == sel!(ideGitBranchHere:) {
        branch_at(panel, commit.hash.clone());
    } else if action == sel!(ideGitTagHere:) {
        tag_at(panel, commit.hash.clone());
    } else if action == sel!(ideGitCherryPick:) {
        pick(panel, Task::CherryPick, commit.hash.clone());
    } else if action == sel!(ideGitRevert:) {
        pick(panel, Task::Revert, commit.hash.clone());
    }
}

/// Asks for a name and makes a branch at the commit `hash`, then switches to it.
fn branch_at(panel: &GitPanel, hash: CommitId) {
    let Some(window) = panel.controller().and_then(|c| c.window()) else {
        return;
    };
    let info = tf(
        "Er beginnt bei Commit {}, und Git wechselt gleich zu ihm.",
        &[hash.short()],
    );
    let handle = panel.handle();
    sheets::branch_name(&window, t("Neuer Branch"), &info, move |name| {
        handle.with(|panel| {
            let Some(repo) = panel.repo() else { return };
            if !panel.begin(Task::Switch, None) {
                return;
            }
            let handle = panel.handle();
            work::long(
                move || repo.switch_to_new_branch(&name, Some(hash.as_str())),
                move |result| handle.with(|panel| panel.remote().done(panel, result)),
            );
        });
    });
}

/// Asks for a name and a message and makes a tag at the commit `hash`.
fn tag_at(panel: &GitPanel, hash: CommitId) {
    let Some(window) = panel.controller().and_then(|c| c.window()) else {
        return;
    };
    let (handle, short) = (panel.handle(), hash.short().to_string());
    sheets::tag(&window, &short, move |name, message| {
        handle.with(|panel| {
            let Some(repo) = panel.repo() else { return };
            if !panel.begin(Task::Tag, None) {
                return;
            }
            let handle = panel.handle();
            let theirs = name.clone();
            work::long(
                move || repo.one_commit(&hash).tag(&theirs, message.as_deref()),
                move |result| {
                    let refused = refused(&name, &result);
                    handle.with(|panel| finish(panel, result, refused));
                },
            );
        });
    });
}

/// Why git made no tag `name` although nothing failed.
fn refused(name: &str, result: &Option<ide_git::Result<Tagged>>) -> Option<String> {
    match result {
        Some(Ok(Tagged::Taken)) => Some(tf("Den Tag „{}“ gibt es schon.", &[name])),
        Some(Ok(Tagged::InvalidName)) => Some(tf("„{}“ ist kein gültiger Name für einen Tag.", &[name])),
        _ => None,
    }
}

/// Picks the commit `hash` onto the current branch or, for `Task::Revert`, undoes it there; conflicts wait in the panel.
fn pick(panel: &GitPanel, task: Task, hash: CommitId) {
    let Some(repo) = panel.repo() else { return };
    if !panel.begin(task, None) {
        return;
    }
    let handle = panel.handle();
    let short = hash.short().to_string();
    work::long(
        move || {
            let commit = repo.one_commit(&hash);
            match task {
                Task::Revert => commit.revert(),
                _ => commit.cherry_pick(),
            }
        },
        move |result| {
            let nothing = matches!(result, Some(Ok(Picked::Nothing))).then(|| nothing_to_do(task, &short));
            handle.with(|panel| finish(panel, result, nothing));
        },
    );
}

/// What the panel says when `task` had nothing to commit for the commit `short`.
fn nothing_to_do(task: Task, short: &str) -> String {
    match task {
        Task::Revert => tf("Die Änderungen von Commit {} sind schon rückgängig gemacht.", &[short]),
        _ => tf(
            "Der aktuelle Branch enthält die Änderungen von Commit {} schon.",
            &[short],
        ),
    }
}

/// Ends the task of `panel` that gave `result`; `said` is what the panel says when git changed nothing.
pub(crate) fn finish<T>(panel: &GitPanel, result: Option<ide_git::Result<T>>, said: Option<String>) {
    panel.remote().done(panel, result.map(|result| result.map(drop)));
    if let Some(said) = said {
        panel.set_problem(Some(Problem::plain(said)));
    }
}

#[cfg(test)]
mod tests {
    use ide_git::Operation;

    use super::*;
    use crate::model::Phase;

    fn commit(parents: usize) -> Commit {
        Commit {
            hash: CommitId::parse(&"c".repeat(40)).unwrap(),
            parents: vec![CommitId::parse(&"a".repeat(40)).unwrap(); parents],
            subject: String::new(),
            body: String::new(),
            author_name: String::new(),
            author_email: String::new(),
            author_time: 0,
            refs: vec![],
        }
    }

    fn ready() -> State {
        State {
            phase: Phase::Ready,
            ..State::default()
        }
    }

    /// Whether a branch, a tag, a pick and a revert can start.
    fn four(state: &State, commit: &Commit, in_head: bool) -> [bool; 4] {
        [
            sel!(ideGitBranchHere:),
            sel!(ideGitTagHere:),
            sel!(ideGitCherryPick:),
            sel!(ideGitRevert:),
        ]
        .map(|action| can(state, action, commit, in_head))
    }

    #[test]
    fn a_commit_of_the_current_branch_is_not_picked_and_a_merge_neither_picked_nor_reverted() {
        assert_eq!(four(&ready(), &commit(1), false), [true; 4]);
        assert_eq!(four(&ready(), &commit(0), false), [true; 4], "a root commit");
        assert_eq!(four(&ready(), &commit(1), true), [true, true, false, true]);
        assert_eq!(four(&ready(), &commit(2), false), [true, true, false, false]);
        assert_eq!(four(&ready(), &commit(2), true), [true, true, false, false]);
    }

    #[test]
    fn what_runs_holds_back_every_change_and_a_stop_at_conflicts_new_commits() {
        let mut busy = ready();
        assert!(busy.begin(Task::Fetch, None));
        assert_eq!(four(&busy, &commit(1), false), [false; 4]);
        assert!(can(&busy, sel!(ideGitCopyHash:), &commit(1), false));
        let mut stopped = ready();
        stopped.operation = Some(Operation::Merge);
        assert_eq!(four(&stopped, &commit(1), false), [true, true, false, false]);
        assert_eq!(
            four(&State::default(), &commit(1), false),
            [false; 4],
            "nothing is read"
        );
    }

    #[test]
    fn voiceover_gets_only_the_actions_that_suit_the_commit() {
        let actions = |parents: usize, in_head: bool| -> Vec<Sel> {
            let entries = fitting(&commit(parents), in_head);
            entries.into_iter().filter_map(|(_, action)| action).collect()
        };
        assert_eq!(actions(1, false).len(), 7);
        assert!(!actions(1, true).contains(&sel!(ideGitCherryPick:)));
        assert!(actions(1, true).contains(&sel!(ideGitRevert:)));
        assert_eq!(actions(2, false).len(), 5);
    }

    #[test]
    fn a_tag_that_was_not_made_and_a_commit_with_nothing_to_do_are_told_by_name() {
        assert!(refused("v1", &Some(Ok(Tagged::Taken))).is_some_and(|said| said.contains("v1")));
        assert!(refused("a b", &Some(Ok(Tagged::InvalidName))).is_some_and(|said| said.contains("a b")));
        assert_eq!(refused("v1", &Some(Ok(Tagged::Made))), None);
        let picked = nothing_to_do(Task::CherryPick, "abc");
        assert!(picked.contains("abc"));
        assert_ne!(picked, nothing_to_do(Task::Revert, "abc"));
    }
}
