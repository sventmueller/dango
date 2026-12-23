//! The file behind an editor as the editor follows it: whether its tab shows it unsaved, the save that writes it, the
//! looks at the disk, the copy against a crash, and what the bar above says about the file.

use std::cell::{Cell, RefCell};

use ide_document::recovery::RecoveryId;
use objc2::DefinedClass;

use super::view::EditorTextView;
use super::{conflict, on_disk, saving};
use crate::followers::{Follower, Turn};

/// What an editor knows of its file beside the document.
pub(crate) struct File {
    /// The dirty state the tab shows, to update it only on a change.
    pub(super) shown_dirty: Cell<bool>,
    /// The writes of the document to its file, who hears of them and the saves that wait for them.
    pub(super) writes: RefCell<saving::Writes<saving::Then>>,
    /// The user gave up the unsaved text for a close that still waits for another editor's save.
    pub(super) given_up: Cell<bool>,
    /// Counts the looks at the file on disk, so that only the answer to the latest is followed.
    pub(super) disk_asked: Cell<u64>,
    /// The look at the file that waits for the running write to end.
    pub(super) disk_waits: Cell<Option<on_disk::Look>>,
    /// Names the copy of the unsaved text against a crash, the one a restored view came from.
    pub(super) recovery: RecoveryId,
    /// What the bar above the editor is about: a change of the file on disk, conflict markers or a gone file.
    pub(super) conflict: RefCell<Option<conflict::State>>,
    /// Counts the merges asked for and settled otherwise, so that only the answer to the latest is taken.
    pub(super) merge_asked: Cell<u64>,
    /// Counts the readings in an encoding the user chose, so that only the answer to the latest is taken.
    pub(super) encoding_asked: Cell<u64>,
    /// The text was converted to UTF-8, which forgets the encoding kept for the file once a save wrote it.
    pub(super) converted: Cell<bool>,
}

impl File {
    /// The state of a new editor whose copy against a crash is `recovery`.
    pub(super) fn new(recovery: RecoveryId) -> File {
        File {
            shown_dirty: Cell::new(false),
            writes: RefCell::default(),
            given_up: Cell::new(false),
            disk_asked: Cell::new(0),
            disk_waits: Cell::new(None),
            recovery,
            conflict: RefCell::new(None),
            merge_asked: Cell::new(0),
            encoding_asked: Cell::new(0),
            converted: Cell::new(false),
        }
    }
}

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
            crate::opening::keep_if_preview(view.cx(), workspace.id(), tab);
        }
    }
}
