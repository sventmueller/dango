//! What the context menu of a row offers, as actions for VoiceOver, and the entry every file's menu has.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, Sel};
use objc2::{AnyThread, sel};
use objc2_app_kit::NSAccessibilityCustomAction;
use splat_i18n::t;

use super::host::with_panel;
use super::model::{Mark, Model, RowKey};
use ide_ui_common::util::ns;

/// Whether the row of `key` is of a file git may know, whose menu then offers its history (E567).
pub(super) fn has_history(model: &Model, key: &RowKey) -> bool {
    match key {
        RowKey::File(section, path) => model
            .file(*section, path)
            .is_some_and(|row| row.mark != Mark::Untracked && !row.is_folder()),
        _ => is_past(key),
    }
}

/// Whether the row of `key` is of a file as a commit, a stash entry or a worktree changed it.
fn is_past(key: &RowKey) -> bool {
    matches!(
        key,
        RowKey::CommitFile(..) | RowKey::StashFile(..) | RowKey::WorktreeFile(..)
    )
}

/// The entry of a file's menu that shows its history.
pub(super) fn history_entry() -> (&'static str, Option<Sel>) {
    (t("Verlauf der Datei"), Some(sel!(ideGitFileHistory:)))
}

/// The menu entries of `key` as actions on the panel `id` for VoiceOver, which reaches no context menu.
pub(super) fn custom_actions(
    id: u64,
    key: &RowKey,
    entries: &[(&str, Option<Sel>)],
) -> Vec<Retained<NSAccessibilityCustomAction>> {
    let history = is_past(key).then(history_entry);
    entries
        .iter()
        .chain(&history)
        .filter_map(|(title, action)| Some((*title, (*action)?)))
        .map(|(title, action)| {
            let key = key.clone();
            let handler = RcBlock::new(move || -> Bool {
                ide_ui_common::util::guarded((), || with_panel(id, |p| p.run_row_action(action, vec![key.clone()])));
                Bool::YES
            });
            NSAccessibilityCustomAction::initWithName_handler(
                NSAccessibilityCustomAction::alloc(),
                &ns(title),
                Some(&handler),
            )
        })
        .collect()
}
