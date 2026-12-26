//! The file behind an editor as the editor follows it: whether its tab shows it unsaved, the save that writes it, the
//! looks at the disk, the copy against a crash, and what the bar above says about the file.

use ide_ui_common::workspace_host::Tabs;
use objc2::DefinedClass;

use crate::followers::Turn;
use crate::view::{EditorTextView, Follower};

/// Shows the dirty state of the view's document on its tab when it changed.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub fn update_dirty(view: &EditorTextView) {
    let dirty = view.document().is_dirty();
    if dirty == view.ivars().file.shown_dirty.get() {
        return;
    }
    show_dirty(view, dirty);
}

/// The tab shows whether the text is saved.
pub(crate) const DIRTY: Follower = Follower::once(ide_core::signpost::name!("edit: dirty"), Turn::Show, |view, _| {
    update_dirty(view)
})
.restarting(show_dirty_anew);

/// Shows the dirty state of the view's document on its tab, whatever the tab showed before.
pub(super) fn show_dirty_anew(view: &EditorTextView) {
    let dirty = view.document().is_dirty();
    show_dirty(view, dirty);
}

fn show_dirty(view: &EditorTextView, dirty: bool) {
    view.ivars().file.shown_dirty.set(dirty);
    if let (Some(workspace), Some(tab)) = (view.workspace(), view.ivars().tab.get()) {
        crate::host::events_host().set_tab_dirty(workspace.id(), tab, dirty);
        if dirty {
            workspace.keep_tab(tab);
        }
    }
}
