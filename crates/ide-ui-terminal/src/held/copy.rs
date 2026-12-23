//! Copy mode (F111) of a terminal view, while it is on.

pub(crate) mod model;

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2_app_kit::{NSTextField, NSView};

use self::model::CopyMode;

/// Copy mode (F111) of a terminal view, while it is on.
#[derive(Default)]
pub(crate) struct CopyState {
    pub(crate) on: RefCell<Option<Copy>>,
}

/// Copy mode of one view: its state and what it shows over the terminal.
pub(crate) struct Copy {
    pub(crate) mode: CopyMode,
    pub(crate) cursor: Retained<NSView>,
    /// The status's capsule, in the view's bottom right corner.
    pub(crate) badge: Retained<NSView>,
    pub(crate) status: Retained<NSTextField>,
    /// The program wrote since copy mode last took the rows.
    pub(crate) stale: bool,
}

impl CopyState {
    pub(crate) fn is_on(&self) -> bool {
        self.on.borrow().is_some()
    }

    /// About the bytes copy mode holds while it is on: its copy of the rows.
    pub(crate) fn held(&self) -> usize {
        self.on.borrow().as_ref().map_or(0, |copy| copy.mode.held())
    }
}
