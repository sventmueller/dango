//! Bringing the table up to the feed's rows: only rows that changed are built again, new ones are added below, and
//! the heights rows had keep the rows above from jumping; and keeping the newest line in view.

use objc2::DefinedClass;
use objc2_core_foundation::{CGFloat, CGPoint};
use objc2_foundation::{NSArray, NSIndexPath, NSInteger};
use objc2_ui_kit::{NSIndexPathUIKitAdditions, UITableView, UITableViewRowAnimation, UITableViewScrollPosition};

use super::ThreadController;
use crate::feed::{Row, differing};

/// The height a row is taken to have before it showed.
pub(super) const ESTIMATE: CGFloat = 64.0;

fn paths(rows: impl Iterator<Item = usize>) -> objc2::rc::Retained<NSArray<NSIndexPath>> {
    let paths: Vec<_> = rows
        .filter_map(|n| NSInteger::try_from(n).ok())
        .map(|n| NSIndexPath::indexPathForRow_inSection(n, 0))
        .collect();
    NSArray::from_retained_slice(&paths)
}

impl ThreadController {
    /// Shows `rows` in place of the rows shown, building only the cells of rows that changed.
    pub(super) fn replace_rows(&self, table: &UITableView, rows: Vec<Row>) {
        let (old_len, new_len) = (self.ivars().rows.borrow().len(), rows.len());
        let changed = differing(&self.ivars().rows.borrow(), &rows);
        *self.ivars().rows.borrow_mut() = rows;
        let Some(changed) = changed else {
            self.ivars().heights.borrow_mut().clear();
            table.reloadData();
            return;
        };
        let common = old_len.min(new_len);
        self.ivars()
            .heights
            .borrow_mut()
            .retain(|row, _| *row < common && !changed.contains(row));
        table.beginUpdates();
        table.reloadRowsAtIndexPaths_withRowAnimation(&paths(changed.into_iter()), UITableViewRowAnimation::None);
        table.deleteRowsAtIndexPaths_withRowAnimation(&paths(common..old_len), UITableViewRowAnimation::Fade);
        table.insertRowsAtIndexPaths_withRowAnimation(&paths(common..new_len), UITableViewRowAnimation::Fade);
        table.endUpdates();
    }

    /// Row `path` showed `height` high.
    pub(super) fn shown_height(&self, path: &NSIndexPath, height: CGFloat) {
        if let Ok(row) = usize::try_from(path.row())
            && height > 0.0
        {
            self.ivars().heights.borrow_mut().insert(row, height);
        }
    }

    /// The height row `path` had when it last showed, else [`ESTIMATE`].
    pub(super) fn estimated_height(&self, path: &NSIndexPath) -> CGFloat {
        usize::try_from(path.row())
            .ok()
            .and_then(|row| self.ivars().heights.borrow().get(&row).copied())
            .unwrap_or(ESTIMATE)
    }

    pub(super) fn at_bottom(&self) -> bool {
        let Some(table) = self.ivars().table.get() else {
            return true;
        };
        let inset = table.adjustedContentInset();
        let seen = table.contentOffset().y + table.bounds().size.height - inset.bottom;
        seen >= table.contentSize().height - 24.0
    }

    /// Brings the newest line into view.
    pub(super) fn scroll_to_end(&self, animated: bool) {
        let Some(table) = self.ivars().table.get() else { return };
        let count = self.ivars().rows.borrow().len();
        self.ivars().stuck.set(true);
        let Some(last) = count.checked_sub(1).and_then(|n| NSInteger::try_from(n).ok()) else {
            return;
        };
        table.layoutIfNeeded();
        let path = NSIndexPath::indexPathForRow_inSection(last, 0);
        table.scrollToRowAtIndexPath_atScrollPosition_animated(&path, UITableViewScrollPosition::Bottom, animated);
        if !animated {
            self.settle_at_end();
        }
    }

    /// Moves the table to its true end: scrolling to the last row goes by estimated heights of rows not laid out yet,
    /// which fall short once those rows get their real heights.
    pub(super) fn settle_at_end(&self) {
        let Some(table) = self.ivars().table.get() else { return };
        for _ in 0..3 {
            table.layoutIfNeeded();
            let inset = table.adjustedContentInset();
            let end = (table.contentSize().height + inset.bottom - table.bounds().size.height).max(-inset.top);
            let offset = table.contentOffset();
            if (offset.y - end).abs() < 0.5 {
                return;
            }
            table.setContentOffset_animated(CGPoint { x: offset.x, y: end }, false);
        }
    }

    /// Keeps the newest line in view when the keyboard or the bar changes the table's height.
    pub(super) fn laid_out(&self) {
        if let Some(bar) = self.ivars().bar.get() {
            bar.fit();
        }
        let Some(table) = self.ivars().table.get() else { return };
        let height = table.bounds().size.height;
        if (height - self.ivars().height.get()).abs() > 0.5 {
            self.ivars().height.set(height);
            // While a finger drags the keyboard away the height changes every frame; the end is found once it lets go.
            if self.ivars().stuck.get() && !table.isTracking() {
                self.scroll_to_end(false);
            }
        }
    }
}
