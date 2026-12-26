//! What an editor knows of its file beside the document.

use std::cell::{Cell, RefCell};

use ide_document::Revision;
use ide_document::recovery::RecoveryId;

use super::EditorTextView;
use crate::held::conflict;
use crate::held::outcome::Outcome;
use crate::held::shared::Look;
use crate::held::writes::Writes;

/// What an editor knows of its file beside the document.
pub(crate) struct File {
    /// The dirty state the tab shows, to update it only on a change.
    pub(crate) shown_dirty: Cell<bool>,
    /// The writes of the document to its file, who hears of them and the saves that wait for them.
    pub(crate) writes: RefCell<Writes<Saved>>,
    /// The revision whose unsaved text the user gave up for a close that still waits for another editor's save.
    pub(crate) given_up: Cell<Option<Revision>>,
    /// Counts the looks at the file on disk, so that only the answer to the latest is followed.
    pub(crate) disk_asked: Cell<u64>,
    /// The look at the file that waits for the running write to end.
    pub(crate) disk_waits: Cell<Option<Look>>,
    /// Names the copy of the unsaved text against a crash, the one a restored view came from.
    pub(crate) recovery: RecoveryId,
    /// What the bar above the editor is about: a change of the file on disk, conflict markers or a gone file.
    pub(crate) conflict: RefCell<Option<conflict::State>>,
    /// Counts the merges asked for and settled otherwise, so that only the answer to the latest is taken.
    pub(crate) merge_asked: Cell<u64>,
    /// Counts the readings in an encoding the user chose, so that only the answer to the latest is taken.
    pub(crate) encoding_asked: Cell<u64>,
    /// The text was converted to UTF-8, which forgets the encoding kept for the file once a save wrote it.
    pub(crate) converted: Cell<bool>,
    /// Why the last save of its own failed, for when the user comes back to it (E562).
    pub(crate) unsaved_because: RefCell<Option<String>>,
}

impl File {
    /// The state of a new editor whose copy against a crash is `recovery`.
    pub(crate) fn new(recovery: RecoveryId) -> File {
        File {
            shown_dirty: Cell::new(false),
            writes: RefCell::default(),
            given_up: Cell::new(None),
            disk_asked: Cell::new(0),
            disk_waits: Cell::new(None),
            recovery,
            conflict: RefCell::new(None),
            merge_asked: Cell::new(0),
            encoding_asked: Cell::new(0),
            converted: Cell::new(false),
            unsaved_because: RefCell::new(None),
        }
    }
}

/// What runs on the main thread once a save is over, told how it ended.
pub(crate) type Saved = Box<dyn FnOnce(&EditorTextView, Outcome)>;
