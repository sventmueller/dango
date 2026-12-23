//! What the context menu of a row offers, as actions for VoiceOver.

use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::{Bool, Sel};
use objc2_app_kit::NSAccessibilityCustomAction;

use super::host::with_panel;
use super::model::RowKey;
use ide_ui_common::util::ns;

/// The menu entries of `key` as actions on the panel `id` for VoiceOver, which reaches no context menu.
pub(super) fn custom_actions(
    id: u64,
    key: &RowKey,
    entries: &[(&str, Option<Sel>)],
) -> Vec<Retained<NSAccessibilityCustomAction>> {
    entries
        .iter()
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
