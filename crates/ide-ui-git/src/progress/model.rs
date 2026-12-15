//! What the panel's header and progress row decide without AppKit: which branches the popup lists, which controls
//! may start something, and how often git's progress is worth showing.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use ide_git::Operation;

use crate::model::State;

/// How often progress reaches the main thread at most, unless git moves to another phase.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// When git's progress last went to the main thread, and in which phase.
#[derive(Default)]
pub(crate) struct Throttle {
    last: Option<(Instant, String)>,
}

impl Throttle {
    /// Whether progress in `phase` at `now` is shown: the first, a new phase, or one at least `PROGRESS_INTERVAL` later.
    pub(crate) fn due(&mut self, phase: &str, now: Instant) -> bool {
        let due = self
            .last
            .as_ref()
            .is_none_or(|(at, last)| last != phase || now.duration_since(*at) >= PROGRESS_INTERVAL);
        if due {
            self.last = Some((now, phase.to_string()));
        }
        due
    }
}

/// The branches the branch popup lists, in its order.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct BranchMenu<'a> {
    /// The local branches, with the current one first when git did not list it.
    pub(crate) locals: Vec<&'a str>,
    /// The remote branches no local branch of the same name follows, without the remotes' `HEAD`.
    pub(crate) remotes: Vec<&'a str>,
}

/// The menu of `branches`, as names and whether they are remote, while HEAD is on `head`.
pub(crate) fn branch_menu<'a>(
    branches: impl IntoIterator<Item = (&'a str, bool)> + Clone,
    head: Option<&'a str>,
) -> BranchMenu<'a> {
    let listed: Vec<&str> = branches
        .clone()
        .into_iter()
        .filter(|(_, remote)| !remote)
        .map(|(name, _)| name)
        .collect();
    let mut locals = listed.clone();
    if let Some(head) = head
        && !locals.contains(&head)
    {
        locals.insert(0, head);
    }
    let local: HashSet<&str> = listed.into_iter().collect();
    let remotes = branches
        .into_iter()
        .filter(|(name, remote)| *remote && !name.ends_with("/HEAD"))
        .map(|(name, _)| name)
        .filter(|name| name.split_once('/').is_none_or(|(_, short)| !local.contains(short)))
        .collect();
    BranchMenu { locals, remotes }
}

/// The distance to the upstream as the header shows it, while the branch is ahead or behind.
pub(crate) fn distance(ahead_behind: Option<(u32, u32)>) -> Option<String> {
    match ahead_behind {
        Some((ahead, behind)) if ahead > 0 || behind > 0 => Some(format!("↑{ahead} ↓{behind}")),
        _ => None,
    }
}

/// What git does and, when it says, how far it got.
pub(crate) fn progress_text(phase: &str, percent: Option<u8>) -> String {
    match percent {
        Some(percent) => format!("{phase} {percent} %"),
        None => phase.to_string(),
    }
}

/// Which of the panel's controls may start something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Enabled {
    pub(crate) fetch: bool,
    pub(crate) commit: bool,
    /// Resuming the merge, rebase or stash apply that waits.
    pub(crate) resume: bool,
    pub(crate) abort: bool,
    /// Pull and push, which need a branch.
    pub(crate) remote: bool,
    pub(crate) branch: bool,
}

/// What `state` lets start: nothing while something runs, no commit while a rebase, cherry-pick or revert steps, no
/// pull or push on a detached HEAD, and resuming only once the conflicts are resolved, except a stash apply's.
pub(crate) fn enabled(state: &State) -> Enabled {
    let idle = state.busy.is_none();
    let stepping = matches!(
        state.operation,
        Some(Operation::Rebase | Operation::CherryPick | Operation::Revert)
    );
    let stash_conflict = state.stash_apply.is_some();
    Enabled {
        fetch: idle,
        commit: idle && !stepping,
        resume: idle && (stash_conflict || state.model.conflicts.is_empty()),
        abort: idle,
        remote: idle && state.branch.head.is_some(),
        branch: idle,
    }
}

#[cfg(test)]
mod tests;
