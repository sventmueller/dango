//! The table of the history: bringing it up to new rows by building only those that changed, keeping the heights rows
//! had, which spares those above a jump, and keeping the newest line in view.

use std::cell::{Cell, RefCell};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_core_foundation::{CGFloat, CGPoint, CGRect};
use objc2_foundation::{NSArray, NSIndexPath, NSInteger};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, UIContentUnavailableConfiguration, UIContentUnavailableView, UIControlEvents, UIImage,
    UIRefreshControl, UIScrollViewKeyboardDismissMode, UITableView, UITableViewCellSeparatorStyle,
    UITableViewRowAnimation, UITableViewScrollPosition, UITableViewStyle, UIView,
};

use super::ThreadController;
use crate::appearance::ns;
use crate::feed::Row;
use crate::staleness::footer::Footer;
use crate::thread_model::reading::Behind;
use crate::thread_model::rows::{Change, ESTIMATE, Rows, Tap};

pub(super) struct History {
    pub(super) table: Retained<UITableView>,
    rows: RefCell<Rows>,
    /// The newest line is in view, so new ones scroll it along.
    stuck: Cell<bool>,
    height: Cell<f64>,
}

impl History {
    /// The empty history of `owner`, which answers its table and, where it can be `pulled`, `refresh:`.
    pub(super) fn new(mtm: MainThreadMarker, owner: &ThreadController, pulled: bool) -> History {
        let table = UITableView::initWithFrame_style(UITableView::alloc(mtm), CGRect::ZERO, UITableViewStyle::Plain);
        table.setSeparatorStyle(UITableViewCellSeparatorStyle::None);
        table.setKeyboardDismissMode(UIScrollViewKeyboardDismissMode::Interactive);
        table.setEstimatedRowHeight(ESTIMATE);
        // SAFETY: the controller owns the table, so it outlives the table's weak references to it.
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(owner)));
            table.setDelegate(Some(ProtocolObject::from_ref(owner)));
        }
        if pulled {
            let control = UIRefreshControl::new(mtm);
            // SAFETY: the controller answers `refresh:` and outlives its own table's control.
            unsafe {
                control.addTarget_action_forControlEvents(Some(owner), sel!(refresh:), UIControlEvents::ValueChanged)
            };
            table.setRefreshControl(Some(&control));
        }
        History {
            table,
            rows: RefCell::default(),
            stuck: Cell::new(true),
            height: Cell::new(0.0),
        }
    }

    pub(super) fn count(&self) -> usize {
        self.rows.borrow().all().len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.rows.borrow().is_empty()
    }

    /// A prompt sent from here has not shown up in the thread yet.
    pub(super) fn waits(&self) -> bool {
        self.rows.borrow().waits()
    }

    pub(super) fn shows(&self, rows: &[Row]) -> bool {
        self.rows.borrow().all() == rows
    }

    pub(super) fn row(&self, path: &NSIndexPath) -> Option<Row> {
        self.rows.borrow().get(usize::try_from(path.row()).ok()?).cloned()
    }

    /// The first row that `is` says, by its index.
    pub(super) fn find<T>(&self, is: impl Fn(&Row) -> Option<T>) -> Option<(NSInteger, T)> {
        let rows = self.rows.borrow();
        let (at, found) = (rows.all().iter().enumerate()).find_map(|(at, row)| Some((at, is(row)?)))?;
        Some((NSInteger::try_from(at).ok()?, found))
    }

    pub(super) fn tap(&self, path: &NSIndexPath) -> Option<Tap> {
        self.rows.borrow().tap(usize::try_from(path.row()).ok()?)
    }

    /// Shows `rows` in place of the rows shown, building only the cells of rows that changed; whether any did.
    pub(super) fn show(&self, rows: Vec<Row>) -> bool {
        let change = self.rows.borrow_mut().replace(rows);
        match change {
            Change::Nothing => return false,
            Change::Reload => self.table.reloadData(),
            Change::Rows { again, gone, new } => self.swap(&paths(again.into_iter()), &paths(gone), &paths(new)),
        }
        true
    }

    /// Shows `rows` after the group of tool calls at `path` opened or closed, fading its calls in or out below it.
    pub(super) fn toggle(&self, path: &NSIndexPath, rows: Vec<Row>) {
        let Ok(at) = usize::try_from(path.row()) else { return };
        let (gone, new) = self.rows.borrow_mut().toggle(at, rows);
        let table = &self.table;
        table.beginUpdates();
        table.deleteRowsAtIndexPaths_withRowAnimation(&paths(gone), UITableViewRowAnimation::Fade);
        table.insertRowsAtIndexPaths_withRowAnimation(&paths(new), UITableViewRowAnimation::Fade);
        table.endUpdates();
        self.swap(&NSArray::from_slice(&[path]), &NSArray::new(), &NSArray::new());
    }

    /// Builds the rows `again` anew, takes out those `gone` and puts in the `new` ones, all at once: UIKit keeps the old
    /// cell of a reloaded row over the new one until its update ends, and as cells here have no background both texts
    /// would show.
    fn swap(&self, again: &NSArray<NSIndexPath>, gone: &NSArray<NSIndexPath>, new: &NSArray<NSIndexPath>) {
        let table = &self.table;
        let old: Vec<_> = (again.iter().chain(gone.iter()))
            .filter_map(|path| table.cellForRowAtIndexPath(&path))
            .collect();
        let update = RcBlock::new(|| {
            table.beginUpdates();
            table.reloadRowsAtIndexPaths_withRowAnimation(again, UITableViewRowAnimation::None);
            table.deleteRowsAtIndexPaths_withRowAnimation(gone, UITableViewRowAnimation::None);
            table.insertRowsAtIndexPaths_withRowAnimation(new, UITableViewRowAnimation::None);
            table.endUpdates();
            table.layoutIfNeeded();
        });
        UIView::performWithoutAnimation(&update, table.mtm());
        for cell in old {
            cell.setHidden(true);
        }
    }

    /// Builds the row at `path` again, fading.
    pub(super) fn fade(&self, path: &NSIndexPath) {
        self.table
            .reloadRowsAtIndexPaths_withRowAnimation(&NSArray::from_slice(&[path]), UITableViewRowAnimation::Fade);
    }

    /// The row at `path` showed `height` high.
    pub(super) fn showed(&self, path: &NSIndexPath, height: CGFloat) {
        if let Ok(row) = usize::try_from(path.row()) {
            self.rows.borrow_mut().showed(row, height);
        }
    }

    pub(super) fn height(&self, path: &NSIndexPath) -> CGFloat {
        usize::try_from(path.row()).map_or(ESTIMATE, |row| self.rows.borrow().height(row))
    }

    /// Shows a spinner or a reason in place of the history, or takes either away.
    pub(super) fn set_behind(&self, behind: Behind) {
        let mtm = self.table.mtm();
        let shown = match behind {
            Behind::Nothing => None,
            Behind::Loading => Some(UIContentUnavailableConfiguration::loadingConfiguration(mtm)),
            Behind::Blank(blank) => {
                let empty = UIContentUnavailableConfiguration::emptyConfiguration(mtm);
                empty.setImage(UIImage::systemImageNamed(&ns(blank.symbol)).as_deref());
                empty.setText(Some(&ns(blank.text)));
                if !blank.more.is_empty() {
                    empty.setSecondaryText(Some(&ns(&blank.more)));
                }
                Some(empty)
            }
        };
        let background = shown.map(|shown| {
            UIContentUnavailableView::initWithConfiguration(UIContentUnavailableView::alloc(mtm), &shown).into_super()
        });
        self.table.setBackgroundView(background.as_deref());
    }

    pub(super) fn end_refreshing(&self) {
        if let Some(control) = self.table.refreshControl() {
            control.endRefreshing();
        }
    }

    /// Shows how old the history is in `footer` below it, or takes that away while there is none.
    pub(super) fn show_age(&self, footer: &Footer) {
        let moved = if self.is_empty() {
            footer.clear(&self.table)
        } else {
            footer.update(&self.table)
        };
        if moved && self.stuck.get() && !self.table.isTracking() {
            self.settle_at_end();
        }
    }

    pub(super) fn stuck(&self) -> bool {
        self.stuck.get()
    }

    pub(super) fn set_stuck(&self, stuck: bool) {
        self.stuck.set(stuck);
    }

    /// The user scrolled: new lines scroll the history along only from its end.
    pub(super) fn scrolled(&self) {
        let table = &self.table;
        if table.isDragging() || table.isDecelerating() {
            let seen = table.contentOffset().y + table.bounds().size.height - table.adjustedContentInset().bottom;
            self.stuck.set(seen >= table.contentSize().height - 24.0);
        }
    }

    /// Brings the newest line into view.
    pub(super) fn scroll_to_end(&self, animated: bool) {
        self.stuck.set(true);
        let last = self.count().checked_sub(1);
        let Some(last) = last.and_then(|n| NSInteger::try_from(n).ok()) else {
            return;
        };
        self.table.layoutIfNeeded();
        let path = NSIndexPath::indexPathForRow_inSection(last, 0);
        self.table
            .scrollToRowAtIndexPath_atScrollPosition_animated(&path, UITableViewScrollPosition::Bottom, animated);
        if !animated {
            self.settle_at_end();
        }
    }

    /// Moves the table to its true end: scrolling to the last row goes by estimated heights of rows not laid out yet,
    /// which fall short once those rows get their real heights.
    pub(super) fn settle_at_end(&self) {
        let table = &self.table;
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

    /// Keeps the newest line in view when the keyboard or the bar changed the table's height.
    pub(super) fn laid_out(&self) {
        let height = self.table.bounds().size.height;
        if (height - self.height.get()).abs() > 0.5 {
            self.height.set(height);
            // While a finger drags the keyboard away the height changes every frame; the end is found once it lets go.
            if self.stuck.get() && !self.table.isTracking() {
                self.scroll_to_end(false);
            }
        }
    }
}

fn paths(rows: impl Iterator<Item = usize>) -> Retained<NSArray<NSIndexPath>> {
    let paths: Vec<_> = rows
        .filter_map(|n| NSInteger::try_from(n).ok())
        .map(|n| NSIndexPath::indexPathForRow_inSection(n, 0))
        .collect();
    NSArray::from_retained_slice(&paths)
}
