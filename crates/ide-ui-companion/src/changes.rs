//! The checkpoints of an agent thread for the iPhone, their diffs, and restoring one (E250).

use ide_companion::{Changes, Checkpoint, Detail, relative_path};
use ide_core::main_thread::main_soon;
use ide_ui_common::workspace_host::{AgentStatus, Workspace};
use splat_i18n::t;

use crate::answer::{Answer, Off};
use crate::diff;
use crate::finding::find_tab;
use crate::git::{At, outside, stale};
use crate::state::State;

/// How many of a thread's newest checkpoints the iPhone lists, each diffed against the folder now.
const LISTED: usize = 20;

fn gone() -> String {
    t("Den Thread gibt es auf dem Mac nicht mehr.").to_owned()
}

/// The repository of the folder `tab` works in.
fn at_of(workspace: Workspace, tab: &ide_ui_agent::AgentTab) -> At {
    let folder = tab.cwd().to_path_buf();
    let trusted = crate::host::trust_policy_host().folder_trusted(workspace, &folder);
    At::of_folder(folder, trusted)
}

pub(super) fn changes(cx: &State, prefix: &str, session: &str, answer: Answer) {
    let Some((workspace, tab)) = find_tab(cx, prefix, session) else {
        return answer.refuse(gone());
    };
    let listed: Vec<ide_git::Checkpoint> = ide_ui_agent::checkpoints_of(&tab).into_iter().take(LISTED).collect();
    let at = at_of(workspace, &tab);
    ide_ui_agent::with_checkpoints(
        &tab,
        move |store| changes_of(store, &listed, &at),
        move |read| {
            main_soon(move || {
                answer.detail(read.map(Detail::Changes));
            });
        },
    );
}

/// The checkpoints `listed` with the files each changed against the folder now, and the HEAD of `at`; blocks.
fn changes_of(store: &ide_git::Checkpoints, listed: &[ide_git::Checkpoint], at: &At) -> ide_git::Result<Changes> {
    let mut checkpoints = Vec::new();
    for checkpoint in listed {
        checkpoints.push(Checkpoint {
            id: checkpoint.number.to_string(),
            title: checkpoint.label.clone(),
            at: None,
            files: store.diff(checkpoint)?.iter().map(diff::change_of).collect(),
        });
    }
    let reason = checkpoints
        .is_empty()
        .then(|| t("Der Thread hat noch keine Checkpoints.").to_owned());
    Ok(Changes {
        checkpoints,
        head: at.head(),
        reason,
    })
}

/// The checkpoint of `tab` the iPhone names `id`.
fn checkpoint_of(tab: &ide_ui_agent::AgentTab, id: &str) -> Option<ide_git::Checkpoint> {
    ide_ui_agent::checkpoints_of(tab)
        .into_iter()
        .find(|c| c.number.to_string() == id)
}

fn no_checkpoint() -> String {
    t("Den Checkpoint gibt es auf dem Mac nicht mehr.").to_owned()
}

pub(super) fn diff(cx: &State, prefix: &str, session: &str, checkpoint: &str, file: &str, answer: Answer) {
    let Some((_, tab)) = find_tab(cx, prefix, session) else {
        return answer.refuse(gone());
    };
    let Some(checkpoint) = checkpoint_of(&tab, checkpoint) else {
        return answer.refuse(no_checkpoint());
    };
    let Some(path) = relative_path(file).filter(|p| !p.is_empty()) else {
        return answer.refuse(outside());
    };
    ide_ui_agent::with_checkpoints(
        &tab,
        move |store| diff_since(store, &checkpoint, &path),
        move |read| {
            main_soon(move || {
                answer.detail(read.map(Detail::Diff));
            });
        },
    );
}

/// The diff of file `path` between `checkpoint` and the folder now; blocks.
fn diff_since(
    store: &ide_git::Checkpoints,
    checkpoint: &ide_git::Checkpoint,
    path: &str,
) -> ide_git::Result<ide_companion::FileDiff> {
    let diffs = store.diff(checkpoint)?;
    let found = diffs.iter().find(|d| diff::path_of(d) == path);
    Ok(diff::view(path, found))
}

pub(super) fn restore(cx: &State, prefix: &str, session: &str, checkpoint: &str, head: &str, answer: Answer) {
    let Some((workspace, tab)) = find_tab(cx, prefix, session) else {
        return answer.refuse(gone());
    };
    if matches!(tab.agent_status(), AgentStatus::Running | AgentStatus::Waiting) {
        return answer.refuse(t("Der Agent arbeitet noch. Setze zurück, wenn er fertig ist."));
    }
    if checkpoint_of(&tab, checkpoint).is_none() {
        return answer.refuse(no_checkpoint());
    }
    let at = at_of(workspace, &tab);
    let (prefix, session, checkpoint, head) = (
        prefix.to_owned(),
        session.to_owned(),
        checkpoint.to_owned(),
        head.to_owned(),
    );
    let work = move || at.head();
    answer.after(Off::Lane(&ide_core::lane::WORK), work, move |cx, now, answer| {
        if now != head {
            return answer.refuse(stale());
        }
        let Some((_, tab)) = find_tab(cx, &prefix, &session) else {
            return answer.refuse(gone());
        };
        let Some(checkpoint) = checkpoint_of(&tab, &checkpoint) else {
            return answer.refuse(no_checkpoint());
        };
        ide_ui_agent::restore_checkpoint(&tab, checkpoint, move |restored| answer.done(restored));
    });
}

#[cfg(test)]
mod tests;
