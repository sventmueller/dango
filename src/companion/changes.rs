//! The checkpoints of an agent thread for the iPhone, their diffs, and restoring one (E250).

use ide_companion::{Changes, Checkpoint, Detail, relative_path};
use ide_core::main_thread::main_soon;
use ide_ui_common::workspace_host::AgentStatus;
use splat_i18n::t;

use super::answer::{Answer, Off};
use super::commands::find_tab;
use super::diff;
use super::git::{At, outside, stale};
use crate::context::AppContext;

/// How many of a thread's newest checkpoints the iPhone lists, each diffed against the folder now.
const LISTED: usize = 20;

fn gone() -> String {
    t("Den Thread gibt es auf dem Mac nicht mehr.").to_owned()
}

/// The repository of the folder `tab` works in.
fn at_of(tab: &ide_ui_agent::AgentTab) -> At {
    let folder = tab.cwd().to_path_buf();
    let trusted = crate::project::is_trusted(&folder);
    At::of_folder(folder, trusted)
}

pub(super) fn changes(cx: &AppContext, prefix: &str, session: &str, answer: Answer) {
    let Some(tab) = find_tab(cx, prefix, session) else {
        return answer.refuse(cx, gone());
    };
    let listed: Vec<ide_git::Checkpoint> = ide_ui_agent::checkpoints_of(&tab).into_iter().take(LISTED).collect();
    let at = at_of(&tab);
    let back = cx.back();
    ide_ui_agent::with_checkpoints(
        &tab,
        move |store| {
            let mut checkpoints = Vec::new();
            for checkpoint in &listed {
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
        },
        move |read| {
            main_soon(move || {
                back.with(|cx| answer.detail(cx, read.map(Detail::Changes)));
            });
        },
    );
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

pub(super) fn diff(cx: &AppContext, prefix: &str, session: &str, checkpoint: &str, file: &str, answer: Answer) {
    let Some(tab) = find_tab(cx, prefix, session) else {
        return answer.refuse(cx, gone());
    };
    let Some(checkpoint) = checkpoint_of(&tab, checkpoint) else {
        return answer.refuse(cx, no_checkpoint());
    };
    let Some(path) = relative_path(file).filter(|p| !p.is_empty()) else {
        return answer.refuse(cx, outside());
    };
    let back = cx.back();
    ide_ui_agent::with_checkpoints(
        &tab,
        move |store| {
            let diffs = store.diff(&checkpoint)?;
            let found = diffs.iter().find(|d| diff::path_of(d) == path);
            Ok(diff::view(&path, found))
        },
        move |read| {
            main_soon(move || {
                back.with(|cx| answer.detail(cx, read.map(Detail::Diff)));
            });
        },
    );
}

pub(super) fn restore(cx: &AppContext, prefix: &str, session: &str, checkpoint: &str, head: &str, answer: Answer) {
    let Some(tab) = find_tab(cx, prefix, session) else {
        return answer.refuse(cx, gone());
    };
    if matches!(tab.agent_status(), AgentStatus::Running | AgentStatus::Waiting) {
        return answer.refuse(cx, t("Der Agent arbeitet noch. Setze zurück, wenn er fertig ist."));
    }
    if checkpoint_of(&tab, checkpoint).is_none() {
        return answer.refuse(cx, no_checkpoint());
    }
    let at = at_of(&tab);
    let (prefix, session, checkpoint, head) = (
        prefix.to_owned(),
        session.to_owned(),
        checkpoint.to_owned(),
        head.to_owned(),
    );
    let work = move || at.head();
    answer.after(cx, Off::Lane(&ide_core::lane::WORK), work, move |cx, now, answer| {
        if now != head {
            return answer.refuse(cx, stale());
        }
        let Some(tab) = find_tab(cx, &prefix, &session) else {
            return answer.refuse(cx, gone());
        };
        let Some(checkpoint) = checkpoint_of(&tab, &checkpoint) else {
            return answer.refuse(cx, no_checkpoint());
        };
        let back = cx.back();
        ide_ui_agent::restore_checkpoint(&tab, checkpoint, move |restored| {
            back.with(|cx| answer.done(cx, restored));
        });
    });
}
