//! Keeps the end of the conversation in view while the user is there: as it grows, and as the field, what is attached to
//! it or the keyboard take room from the list.

use std::cell::Cell;

use objc2::DefinedClass;
use objc2_ui_kit::{UITableView, UITableViewScrollPosition};

use super::HubController;
use crate::screen;

/// How near the end of the list counts as at it.
const NEAR: f64 = 60.0;

#[derive(Default)]
pub(super) struct End {
    /// The user is at the end, so the list stays there.
    stuck: Cell<bool>,
    /// The height the list had last.
    height: Cell<f64>,
}

impl HubController {
    pub(super) fn is_stuck(&self) -> bool {
        self.ivars().end.stuck.get()
    }

    /// The list goes elsewhere than to its end.
    pub(super) fn leave_end(&self) {
        self.ivars().end.stuck.set(false);
    }

    pub(super) fn scrolled(&self) {
        let ivars = self.ivars();
        if let Some(table) = ivars.table.get()
            && (table.isDragging() || table.isDecelerating())
        {
            ivars.end.stuck.set(is_at_end(table));
        }
    }

    pub(crate) fn scroll_to_end(&self, animated: bool) {
        let last = {
            let sections = self.ivars().sections.borrow();
            let Some(section) = sections.len().checked_sub(1) else {
                return;
            };
            (section, sections[section].rows.len().saturating_sub(1))
        };
        self.scroll_to(last, UITableViewScrollPosition::Bottom, animated);
        self.ivars().end.stuck.set(true);
        if !animated {
            self.settle();
        }
    }

    /// Has the list stand at its true end again where the user was at it.
    pub(super) fn settle(&self) {
        if let Some(table) = self.ivars().table.get()
            && self.is_stuck()
            && !table.isTracking()
        {
            screen::settle_at_end(table);
        }
    }

    /// The page was laid out, which may have given the list another height.
    pub(super) fn keep_end(&self) {
        let ivars = self.ivars();
        let Some(table) = ivars.table.get() else { return };
        let height = table.bounds().size.height;
        if (height - ivars.end.height.replace(height)).abs() > 0.5 {
            self.settle();
        }
    }
}

/// Whether `table` was scrolled to its end, rather than resting at its start.
fn is_at_end(table: &UITableView) -> bool {
    let (offset, inset) = (table.contentOffset().y, table.adjustedContentInset());
    let left = table.contentSize().height + inset.bottom - table.bounds().size.height - offset;
    offset > NEAR - inset.top && left < NEAR
}
