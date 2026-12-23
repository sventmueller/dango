//! The rows' heights: estimated, measured as their cards are built, and corrected in the table afterwards.

use std::time::SystemTime;

use ide_thread::{Entry, EntryId, EntryKind};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAnimationContext, NSTableCellView, NSTableRowView, NSView};
use objc2_foundation::NSSize;

use super::stock::Fresh;
use super::{BOTTOM, LEADING, TOP, TRAILING, Timeline, USER_LEADING, ahead};
use crate::cards::noted::{self, Parts};
use crate::cards::{self, Ctx};
use crate::row::{Mark, TimelineRow};
use ide_ui_common::util::{activate, main_soon};

impl Timeline {
    pub(crate) fn row_height(&self, row: usize) -> f64 {
        let Some(entry) = self.entry(row) else { return 20.0 };
        self.known_height(&entry)
    }

    /// The height published to AppKit for `entry`, which stays until a correction tells the table of another one; an
    /// estimate at the current width for an entry without one.
    pub(super) fn known_height(&self, entry: &Entry) -> f64 {
        self.heights.borrow_mut().known(entry.id, |width| {
            cards::estimate(entry, width - leading(entry) - TRAILING) + TOP + BOTTOM
        })
    }

    /// The row view of `row`: the one its entry had before, so a kept cell goes back into the view it was in.
    pub(crate) fn row_view(&self, row: usize) -> Retained<NSTableRowView> {
        let mark = cards::mark(self.entries.borrow().rows(), row);
        let Some(entry) = self.entry(row) else {
            return Retained::into_super(TimelineRow::new(self.mtm, mark));
        };
        let view = self.stock.row(entry.id, || TimelineRow::new(self.mtm, Mark::default()));
        view.set_mark(mark);
        Retained::into_super(view)
    }

    /// The card of `row` in a cell, measured; its row is corrected afterwards when the table had another height.
    pub(crate) fn cell(&self, row: usize) -> Option<Retained<NSView>> {
        let entry = self.entry(row)?;
        let width = self.screen.width();
        self.fit_column(width);
        let before = self.known_height(&entry);
        if let Some((cell, height)) = self.stock.get(&entry, width) {
            self.record_height(row, entry.id, width, before, height);
            return Some(cell);
        }
        let running = self.stock.live().borrow().len();
        let (card, parts) = self.build(&entry, width);
        self.stock.count_built();
        if !self.deferred.is_building() {
            self.build_ahead_soon();
        }
        let cell = in_cell(self.mtm, &card, leading(&entry));
        let height = measure(&cell, width);
        self.record_height(row, entry.id, width, before, height);
        let cell = Retained::into_super(cell);
        self.stock.add(Fresh {
            entry: &entry,
            cell: &cell,
            parts,
            width,
            height,
            runs: self.stock.live().borrow().len() != running,
        });
        Some(cell)
    }

    /// The card of `entry` for rows `width` wide, with its parts that take a new text in place.
    fn build(&self, entry: &Entry, width: f64) -> (Retained<NSView>, Parts) {
        let thread = self.entries.borrow().thread().clone();
        let expanded = self.expanded.borrow();
        let ctx = Ctx {
            mtm: self.mtm,
            width: width - leading(entry) - TRAILING,
            thread: &thread,
            expanded: &expanded,
            target: &self.target,
            cwd: &self.session.cwd,
            inputs: &self.inputs,
            live: self.stock.live(),
            backgrounds: self.session.abilities.backgrounds,
            signs_in_by_terminal: self.session.abilities.signs_in_by_terminal,
            nested: false,
            now: SystemTime::now(),
        };
        noted::collect(&self.inputs, || {
            self.stock.with_figures(entry.id, || cards::build(&ctx, entry))
        })
    }

    /// Notes that the card of `id` in `row` is `after` high at `width` where the table has `before`, and tells the
    /// table on the next turn.
    pub(super) fn record_height(&self, row: usize, id: EntryId, width: f64, before: f64, after: f64) {
        if self.heights.borrow_mut().record(row, id, width, before, after) {
            self.defer();
        }
    }

    /// Flushes the height corrections on the main thread's next turn and, once the frame after it is committed, builds
    /// the cards next to the screen when asked to.
    fn defer(&self) {
        if !self.deferred.ask() {
            return;
        }
        let key = self.key;
        main_soon(move || {
            if let Some(tab) = crate::get(key) {
                let timeline = tab.conversation();
                timeline.deferred.came();
                timeline.flush_corrections();
                if timeline.deferred.take_ahead() {
                    ide_ui_common::util::after_frame(move || tab.conversation().build_ahead());
                }
            }
        });
    }

    /// Asks for the cards next to the screen to be built ahead.
    fn build_ahead_soon(&self) {
        self.deferred.want_ahead();
        self.defer();
    }

    /// Builds the card of the nearest row next to the screen that is not kept yet, one a frame, so a scroll finds it
    /// built instead of building it in the frame that shows it; a card taller than two screens costs more than a frame
    /// to build, so it waits for the scroll as before. While the timeline follows its end, what streams in is built as
    /// it shows, so nothing is built ahead.
    fn build_ahead(&self) {
        if self.backlog.is_waiting() || self.follows() {
            return;
        }
        let visible = self.table.visibleRect();
        let range = self.table.rowsInRect(visible);
        if range.length == 0 {
            return;
        }
        let width = self.screen.width();
        let tallest = 2.0 * visible.size.height;
        for row in ahead::nearest(range.location, range.length) {
            let Some(entry) = self.entry(row) else { continue };
            if self.stock.get(&entry, width).is_none() && self.known_height(&entry) <= tallest {
                {
                    let _building = self.deferred.building();
                    drop(self.cell(row));
                }
                // A card that is not kept, such as one with a running time, would be built again every frame.
                if self.stock.get(&entry, width).is_some() {
                    self.build_ahead_soon();
                }
                return;
            }
        }
    }

    /// Gives the rows rebuilt outside AppKit's own row building their height before the window draws again; the
    /// deferred flush would leave one frame with each changed card in its old row.
    pub(super) fn correct_now(&self) {
        for _ in 0..4 {
            if self.heights.borrow().is_settled() {
                break;
            }
            self.flush_corrections();
        }
    }

    pub(crate) fn flush_corrections(&self) {
        if self.heights.borrow().is_settled() {
            return;
        }
        let corrections = {
            let entries = self.entries.borrow();
            self.heights.borrow_mut().take_corrections(|id| entries.row_of(id))
        };
        let following = self.follows();
        let visible = self.screen.bounds();
        let mut shift = 0.0;
        let set = objc2_foundation::NSMutableIndexSet::new();
        // All old rectangles must be read before publishing any new heights.
        for (row, correction) in &corrections {
            let rect = self.table.rectOfRow(isize::try_from(*row).unwrap_or(0));
            if rect.origin.y + rect.size.height <= visible.origin.y + 1.0 {
                shift += correction.after - correction.before;
            }
            set.addIndex(*row);
        }
        for (_, correction) in &corrections {
            self.heights.borrow_mut().publish(correction);
        }
        NSAnimationContext::beginGrouping();
        NSAnimationContext::currentContext().setDuration(0.0);
        self.table.noteHeightOfRowsWithIndexesChanged(&set);
        NSAnimationContext::endGrouping();
        if following {
            self.screen.follow_end(self.count());
        } else if shift.abs() > 0.5 {
            self.screen.shift_by(shift);
        }
    }

    /// Makes the one column as wide as the table; a table does not do that for a column it was given in code.
    pub(super) fn fit_column(&self, width: f64) {
        let columns = self.table.tableColumns();
        if let Some(column) = columns.firstObject()
            && (column.width() - width).abs() > 0.5
        {
            column.setWidth(width);
        }
    }
}

fn leading(entry: &Entry) -> f64 {
    if matches!(entry.kind, EntryKind::UserMessage(_)) {
        USER_LEADING
    } else {
        LEADING
    }
}

/// `card` in a cell of its own, `leading` points in.
fn in_cell(mtm: MainThreadMarker, card: &NSView, leading: f64) -> Retained<NSTableCellView> {
    let cell = NSTableCellView::new(mtm);
    cell.addSubview(card);
    card.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        card.leadingAnchor()
            .constraintEqualToAnchor_constant(&cell.leadingAnchor(), leading),
        card.trailingAnchor()
            .constraintEqualToAnchor_constant(&cell.trailingAnchor(), -TRAILING),
        card.topAnchor()
            .constraintEqualToAnchor_constant(&cell.topAnchor(), TOP),
    ]);
    let bottom = card
        .bottomAnchor()
        .constraintEqualToAnchor_constant(&cell.bottomAnchor(), -BOTTOM);
    // Below required, so a row the table still has at its estimated height stretches the card, not the rules.
    bottom.setPriority(999.0);
    bottom.setActive(true);
    cell
}

/// The height `cell` needs at `width`.
fn measure(cell: &NSTableCellView, width: f64) -> f64 {
    cell.setFrameSize(NSSize::new(width, 100.0));
    let constraint = cell.widthAnchor().constraintEqualToConstant(width);
    constraint.setActive(true);
    let fitting = cell.fittingSize();
    constraint.setActive(false);
    fitting.height.ceil()
}
