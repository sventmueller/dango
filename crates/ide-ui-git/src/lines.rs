//! The table of a diff's lines, which the diff tab and the review share (E568): the unified view, or the old and the
//! new state in two columns with long lines wrapped, so both sides scroll as one.

use std::cell::{Cell, RefCell};

use ide_git::Line;
use objc2::rc::{Retained, Weak};
use objc2::{ClassType, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSAccessibility, NSScrollView, NSSegmentedControl, NSTableColumn, NSTableColumnResizingOptions, NSTableRowView,
    NSTableView, NSTableViewColumnAutoresizingStyle, NSTableViewGridLineStyle, NSTableViewStyle,
    NSUserInterfaceLayoutDirection, NSView, NSViewFrameDidChangeNotification,
};
use objc2_foundation::{NSIndexSet, NSMutableIndexSet, NSPoint, NSRange, NSSize};
use splat_i18n::t;

use crate::inline::Mark;
use cells::{LineCells, ONE, Part, TWO};
use ide_ui_common::constant;
use ide_ui_common::util::{Observation, guarded, ns, observe, post};
use model::{Columns, Room, Side};
use row_view::{Ground, SideRowView};

pub(crate) mod cells;
pub(crate) mod choice;
pub(crate) mod model;
pub(crate) mod row_view;
mod shown;

pub(crate) use shown::room;

/// The notification that tells open diffs that the size of their text changed.
const FONT_CHANGED: &str = "IDEDiffFontSizeChanged";
const NUMBER_WIDTH: f64 = 46.0;
const MARK_WIDTH: f64 = 14.0;
/// The room between two columns.
const COLUMN_GAP: f64 = 4.0;

/// Has the open diffs take the size of their text from the host again.
pub fn font_size_changed() {
    post(FONT_CHANGED);
}

/// A view that shows a diff in a [`LineTable`], whose rows follow the table's layout.
pub(crate) trait Lined: Message + ClassType + Sized + 'static {
    /// The table, once the view built it.
    fn lines(&self) -> Option<&LineTable>;
    /// Makes the rows anew for `columns`; the row that now holds what the row `top` did.
    fn relined(&self, columns: Columns, top: usize) -> Option<usize>;
    /// Makes the text column of the unified view as wide as the longest line.
    fn fit(&self);
    /// Tells `each` the rows of two columns with the room their texts take.
    fn rooms(&self, each: &mut dyn FnMut(usize, Room));
    /// Takes the new size of a diff's text into what shows beside the lines.
    fn resized(&self) {}
}

/// A scrolling table of diff lines with the switch between its two layouts.
pub(crate) struct LineTable {
    pub(crate) scroll: Retained<NSScrollView>,
    pub(crate) table: Retained<NSTableView>,
    /// The switch between the layouts, which the owner places.
    pub(crate) switch: Retained<NSSegmentedControl>,
    /// The columns of [`ONE`] and of [`TWO`], in their order.
    one: Vec<Retained<NSTableColumn>>,
    two: Vec<Retained<NSTableColumn>>,
    cells: RefCell<LineCells>,
    /// What the user chose, and what the width lets show of it.
    chosen: Cell<Columns>,
    shown: Cell<Columns>,
    /// The width the two columns share by now, and how many characters fit on a line of either.
    width: Cell<f64>,
    per_line: Cell<usize>,
}

impl LineTable {
    /// An empty table in the unified view, labelled `label` for VoiceOver, with its text set in `size` points; `owner`
    /// gets the switch's action, and gives the table its rows and [`watch`] its layout.
    pub(crate) fn new(mtm: MainThreadMarker, owner: &NSView, label: &str, size: f64) -> LineTable {
        let table = NSTableView::initWithFrame(NSTableView::alloc(mtm), ide_ui_common::style::START_FRAME);
        let one = ONE.map(|(id, part)| {
            let title = match part {
                Part::Number(side) => side_title(side),
                Part::Mark => "",
                Part::Text => t("Inhalt"),
            };
            column(mtm, id, title)
        });
        let two = TWO.map(|(id, side, part)| column(mtm, id, if part == Part::Mark { "" } else { side_title(side) }));
        if let Some(text) = one.last() {
            text.setWidth(600.0);
            text.setResizingMask(NSTableColumnResizingOptions::AutoresizingMask);
        }
        table.setHeaderView(None);
        table.setStyle(NSTableViewStyle::Plain);
        table.setIntercellSpacing(NSSize::new(COLUMN_GAP, 0.0));
        table.setGridStyleMask(NSTableViewGridLineStyle::empty());
        // Old stands left of new and code begins at the left whatever the interface's language is.
        table.setUserInterfaceLayoutDirection(NSUserInterfaceLayoutDirection::LeftToRight);
        table.setAccessibilityLabel(Some(&ns(label)));
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), ide_ui_common::style::START_FRAME);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setUserInterfaceLayoutDirection(NSUserInterfaceLayoutDirection::LeftToRight);
        scroll.setDocumentView(Some(&table));
        ide_ui_common::ground::see_through(&scroll);
        let lines = LineTable {
            scroll,
            table,
            switch: choice::switch(mtm, owner),
            one: one.into(),
            two: two.into(),
            cells: RefCell::new(LineCells::new(size)),
            chosen: Cell::new(choice::chosen()),
            shown: Cell::new(Columns::One),
            width: Cell::new(0.0),
            per_line: Cell::new(1),
        };
        lines.size_columns();
        lines.put(Columns::One);
        lines
    }

    /// The layout on view.
    pub(crate) fn columns(&self) -> Columns {
        self.shown.get()
    }

    pub(crate) fn line_height(&self) -> f64 {
        self.cells.borrow().line_height()
    }

    /// How tall the row of two columns is whose texts take `room`.
    pub(crate) fn pair_height(&self, room: Room) -> f64 {
        self.cells.borrow().wrapped_height(room, self.per_line.get())
    }

    /// Makes the text column of the unified view as wide as the longest of `lines`.
    pub(crate) fn fit<'a>(&self, lines: impl Iterator<Item = &'a Line>) {
        if self.shown.get() == Columns::One
            && let Some(text) = self.one.last()
        {
            self.cells.borrow().fit(text, lines);
        }
    }

    /// The cell of `column` for `line` with its marks in the unified view.
    pub(crate) fn line_cell(
        &self,
        column: &NSTableColumn,
        line: &Line,
        mark: Option<&Mark>,
    ) -> Option<Retained<NSView>> {
        self.cells
            .borrow()
            .cell(&self.table, &column.identifier().to_string(), line, mark)
    }

    /// The cell of `column` in two columns, for the line with its marks that `line` finds on a side.
    pub(crate) fn side_cell<'a>(
        &self,
        column: &NSTableColumn,
        line: impl Fn(Side) -> Option<(&'a Line, Option<&'a Mark>)>,
    ) -> Option<Retained<NSView>> {
        self.cells
            .borrow()
            .side_cell(&self.table, &column.identifier().to_string(), line)
    }

    /// The view of a row in two columns, for the line with its marks that `line` finds on a side.
    pub(crate) fn side_row<'a>(
        &self,
        line: impl Fn(Side) -> Option<(&'a Line, Option<&'a Mark>)>,
    ) -> Retained<NSTableRowView> {
        let ground = |side| -> Ground {
            line(side).map(|(line, mark)| (line.kind, mark.is_some_and(|mark| mark.moved.is_some())))
        };
        SideRowView::kept(&self.table, [ground(Side::Old), ground(Side::New)])
    }

    /// Puts the columns of `columns` into the table in place of the others.
    fn put(&self, columns: Columns) {
        let (out, come, resizing) = match columns {
            Columns::One => (
                &self.two,
                &self.one,
                NSTableViewColumnAutoresizingStyle::LastColumnOnlyAutoresizingStyle,
            ),
            Columns::Two => (
                &self.one,
                &self.two,
                NSTableViewColumnAutoresizingStyle::NoColumnAutoresizing,
            ),
        };
        self.shown.set(columns);
        for column in self.table.tableColumns().to_vec() {
            if out.contains(&column) {
                self.table.removeTableColumn(&column);
            }
        }
        self.table.setColumnAutoresizingStyle(resizing);
        for column in come {
            self.table.addTableColumn(column);
        }
        self.scroll.setHasHorizontalScroller(columns == Columns::One);
    }

    /// Gives the columns of the line numbers and the markers the room their text takes.
    fn size_columns(&self) {
        let share = self.cells.borrow().share();
        let parts = ONE
            .iter()
            .map(|(_, part)| part)
            .chain(TWO.iter().map(|(.., part)| part));
        for (column, part) in self.one.iter().chain(&self.two).zip(parts) {
            match part {
                Part::Number(_) => fix(column, NUMBER_WIDTH * share),
                Part::Mark => fix(column, MARK_WIDTH * share),
                Part::Text => {}
            }
        }
    }

    /// Gives either text in two columns half of the width the numbers and the markers leave; how many characters fit
    /// on a line before and now.
    fn halve(&self) -> (usize, usize) {
        let texts = || self.two.iter().zip(TWO).filter(|(_, (.., part))| *part == Part::Text);
        let taken: f64 = self
            .two
            .iter()
            .zip(TWO)
            .filter(|(_, (.., part))| *part != Part::Text)
            .map(|(column, _)| column.width())
            .sum();
        let gaps = self.two.len() as f64 * COLUMN_GAP;
        let width = ((self.width.get() - taken - gaps) / 2.0).floor().max(1.0);
        for (column, _) in texts() {
            fix(column, width);
        }
        let now = self.cells.borrow().per_line(width);
        (self.per_line.replace(now), now)
    }

    /// Draws the rows on view again, whose sides may meet elsewhere now.
    fn redraw(&self) {
        let block = block2::StackBlock::new(|row: std::ptr::NonNull<NSTableRowView>, _: isize| {
            guarded((), || {
                // SAFETY: The table hands the block a row view it keeps alive for the length of the call.
                unsafe { row.as_ref() }.setNeedsDisplay(true);
            });
        });
        self.table.enumerateAvailableRowViewsUsingBlock(&block);
    }

    /// Shows the rows the owner has now; those of two columns differ in height.
    pub(crate) fn reload(&self) {
        match self.shown.get() {
            Columns::One => self.table.reloadData(),
            Columns::Two => self.rebuild(),
        }
    }

    /// Builds the rows anew, each at the height it has now.
    fn rebuild(&self) {
        self.table.reloadData();
        let rows = usize::try_from(self.table.numberOfRows()).unwrap_or(0);
        self.table
            .noteHeightOfRowsWithIndexesChanged(&NSIndexSet::indexSetWithIndexesInRange(NSRange::new(0, rows)));
    }
}

/// Has the table of `view` follow its width, the user's choice of a layout and the size of a diff's text, which `size`
/// tells, while the returned watches live.
pub(crate) fn watch<T: Lined>(mtm: MainThreadMarker, view: &Retained<T>, size: fn() -> f64) -> Vec<Observation> {
    let Some(lines) = view.lines() else { return vec![] };
    let clip = lines.scroll.contentView();
    clip.setPostsFrameChangedNotifications(true);
    let on = |name, object, f: fn(&T, &LineTable, f64), size: fn() -> f64| {
        let weak = Weak::from_retained(view);
        observe(mtm, name, object, move |_| {
            if let Some(view) = weak.load()
                && let Some(lines) = view.lines()
            {
                f(&view, lines, size());
            }
        })
    };
    let resized = constant!(NSViewFrameDidChangeNotification);
    vec![
        on(&ns(FONT_CHANGED), None, take_size, size),
        on(
            &ns(choice::CHANGED),
            None,
            |view, lines, _| take_choice(view, lines),
            size,
        ),
        on(resized, Some(&clip), |view, lines, _| lay_out(view, lines), size),
    ]
}

fn take_size<T: Lined>(view: &T, lines: &LineTable, size: f64) {
    lines.cells.replace(LineCells::new(size));
    lines.size_columns();
    match lines.columns() {
        Columns::One => view.fit(),
        Columns::Two => {
            lines.halve();
        }
    }
    view.resized();
    lines.rebuild();
}

fn take_choice<T: Lined>(view: &T, lines: &LineTable) {
    let chosen = choice::chosen();
    lines.chosen.set(chosen);
    choice::show(&lines.switch, chosen);
    lay_out(view, lines);
}

/// Brings the layout in line with the user's choice and the width: another one keeps the line at the top there, the
/// same one wraps its lines anew.
fn lay_out<T: Lined>(view: &T, lines: &LineTable) {
    let columns = lines.chosen.get().fitting(lines.scroll.frame().size.width);
    let width = lines.scroll.contentSize().width;
    let before = lines.width.replace(width);
    let table = &lines.table;
    if columns != lines.columns() {
        let top = view.relined(columns, table.rowsInRect(table.visibleRect()).location);
        lines.put(columns);
        match columns {
            Columns::One => view.fit(),
            Columns::Two => {
                lines.halve();
            }
        }
        // SAFETY: The sender of the action may be nil.
        unsafe { table.deselectAll(None) };
        lines.rebuild();
        if let Some(top) = top {
            let rect = table.rectOfRow(top.cast_signed());
            table.scrollPoint(NSPoint::new(0.0, rect.origin.y));
        }
    } else if columns == Columns::Two && (width - before).abs() > 0.5 {
        let (before, now) = lines.halve();
        let taller = NSMutableIndexSet::new();
        view.rooms(&mut |row, room| {
            if room.lines(before) != room.lines(now) {
                taller.addIndex(row);
            }
        });
        if taller.count() > 0 {
            table.noteHeightOfRowsWithIndexesChanged(&taller);
        }
        lines.redraw();
    }
}

fn side_title(side: Side) -> &'static str {
    match side {
        Side::Old => t("Alt"),
        Side::New => t("Neu"),
    }
}

fn column(mtm: MainThreadMarker, id: &str, title: &str) -> Retained<NSTableColumn> {
    let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns(id));
    column.setTitle(&ns(title));
    column.setResizingMask(NSTableColumnResizingOptions::NoResizing);
    column
}

/// Makes `column` `width` wide, whatever it was.
fn fix(column: &NSTableColumn, width: f64) {
    // A limit that moves the width does so without the table laying out its cells, so the width comes before both.
    column.setMinWidth(0.0);
    column.setMaxWidth(f64::from(f32::MAX));
    column.setWidth(width);
    column.setMinWidth(width);
    column.setMaxWidth(width);
}
