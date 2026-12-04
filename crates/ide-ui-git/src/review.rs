//! The review of a diff before it is accepted (E224): its files in order, each under a header that collapses it and
//! marks it as looked through, and in each file its hunks, each with a checkbox that keeps or drops it, the checker's
//! findings about its lines and its lines as the diff tab shows them.

mod cells;
mod model;

use std::cell::{Cell, OnceCell, RefCell};
use std::path::Path;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSButton, NSColor, NSControlStateValueOn, NSControlTextEditingDelegate, NSTableColumn, NSTableRowView, NSTableView,
    NSTableViewAnimationOptions, NSTableViewDataSource, NSTableViewDelegate, NSTextField, NSView,
};
use objc2_foundation::{NSIndexSet, NSMutableIndexSet, NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize};
use splat_i18n::t;

use crate::diff_view::{self, LineCells};
use ide_ui_common::util::{guarded, ns, pin_edges};
use model::{HUNK_CAP, Row, Shown};
pub use model::{ReviewFile, ReviewHunk};

const FILE_HEIGHT: f64 = 34.0;
const NOTICE_HEIGHT: f64 = 28.0;
const MORE_HEIGHT: f64 = 30.0;

/// What a [`ReviewDiff`] tells the one who shows it. The review keeps it as long as it lives, so it should reach its
/// owner weakly or by an id.
pub trait ReviewOwner {
    /// The user checked the hunk `id`, which keeps it, or unchecked it, which drops it on acceptance.
    fn hunk_toggled(&self, id: &str, accepted: bool);
    /// The user marked the file at `path` as looked through, or took that back.
    fn file_viewed(&self, path: &Path, viewed: bool);
}

struct State {
    files: Vec<ReviewFile>,
    rows: Vec<Row>,
    shown: Shown,
    enabled: bool,
}

/// The parts of a [`ReviewDiff`].
pub struct ReviewIvars {
    owner: Box<dyn ReviewOwner>,
    table: OnceCell<Retained<NSTableView>>,
    text_column: OnceCell<Retained<NSTableColumn>>,
    cells: LineCells,
    /// The label that measures a finding's height.
    measure: OnceCell<Retained<NSTextField>>,
    /// The width the findings wrap at.
    wrap: Cell<f64>,
    state: RefCell<State>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `ReviewDiff` does not implement Drop.
    /// A diff under review: its files with their hunks, which the user keeps or drops one by one, and marks as looked
    /// through file by file. Lines render in a table as the diff tab's do, so a large diff builds only what is on view.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEGitReviewDiff"]
    #[ivars = ReviewIvars]
    pub struct ReviewDiff;

    unsafe impl NSObjectProtocol for ReviewDiff {}

    unsafe impl NSTableViewDataSource for ReviewDiff {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn row_count(&self, _table: &NSTableView) -> isize {
            guarded(0, || isize::try_from(self.ivars().state.borrow().rows.len()).unwrap_or(0))
        }
    }

    unsafe impl NSControlTextEditingDelegate for ReviewDiff {}

    unsafe impl NSTableViewDelegate for ReviewDiff {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for(&self, table: &NSTableView, column: Option<&NSTableColumn>, row: isize) -> Option<Retained<NSView>> {
            guarded(None, || self.cell(table, column, row))
        }

        #[unsafe(method(tableView:isGroupRow:))]
        fn is_group_row(&self, _table: &NSTableView, row: isize) -> bool {
            guarded(false, || self.row(row).is_some_and(Row::spans))
        }

        #[unsafe(method(tableView:heightOfRow:))]
        fn height_of_row(&self, _table: &NSTableView, row: isize) -> f64 {
            guarded(20.0, || self.height(row))
        }

        #[unsafe(method(tableView:shouldSelectRow:))]
        fn should_select_row(&self, _table: &NSTableView, _row: isize) -> bool {
            false
        }

        #[unsafe(method(tableView:didAddRowView:forRow:))]
        fn did_add_row_view(&self, _table: &NSTableView, view: &NSTableRowView, row: isize) {
            guarded((), || {
                if let Some(kind) = self.line_kind(row) {
                    let color = diff_view::background(kind).unwrap_or_else(NSColor::clearColor);
                    view.setBackgroundColor(&color);
                }
            });
        }
    }

    impl ReviewDiff {
        #[unsafe(method(ideReviewHunk:))]
        fn hunk_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some((tag, on)) = control(sender) {
                    self.toggle_hunk(tag, on);
                }
            });
        }

        #[unsafe(method(ideReviewViewed:))]
        fn viewed_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some((tag, on)) = control(sender) {
                    self.mark_viewed(tag, on);
                }
            });
        }

        #[unsafe(method(ideReviewDisclose:))]
        fn disclose_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some((tag, on)) = control(sender) {
                    self.set_open(tag, on);
                }
            });
        }

        #[unsafe(method(ideReviewMore:))]
        fn more_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some((tag, _)) = control(sender) {
                    self.show_full(tag);
                }
            });
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            guarded((), || self.width_changed());
        }
    }
);

/// The tag of the control that sent an action and whether it is on.
fn control(sender: Option<&AnyObject>) -> Option<(usize, bool)> {
    let button = sender?.downcast_ref::<NSButton>()?;
    Some((
        usize::try_from(button.tag()).ok()?,
        button.state() == NSControlStateValueOn,
    ))
}

impl ReviewDiff {
    /// An empty review that tells `owner` what the user does; [`ReviewDiff::update`] gives it its files.
    pub fn new(mtm: MainThreadMarker, owner: Box<dyn ReviewOwner>) -> Retained<ReviewDiff> {
        let ivars = ReviewIvars {
            owner,
            table: OnceCell::new(),
            text_column: OnceCell::new(),
            cells: LineCells::new(),
            measure: OnceCell::new(),
            wrap: Cell::new(0.0),
            state: RefCell::new(State {
                files: vec![],
                rows: vec![],
                shown: Shown::default(),
                enabled: true,
            }),
        };
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(600.0, 400.0));
        // SAFETY: NSView's designated initializer, called once on the newly allocated object.
        let review: Retained<ReviewDiff> =
            unsafe { msg_send![super(ReviewDiff::alloc(mtm).set_ivars(ivars)), initWithFrame: frame] };
        let (scroll, table, text_column) = diff_view::line_table(mtm, t("Zu prüfende Änderungen"));
        table.setFloatsGroupRows(false);
        // SAFETY: The table holds its data source and delegate weakly; the review owns the table, so it outlives
        // neither.
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(&*review)));
            table.setDelegate(Some(ProtocolObject::from_ref(&*review)));
        }
        review.addSubview(&scroll);
        pin_edges(&scroll, &review);
        let _ = review.ivars().table.set(table);
        let _ = review.ivars().text_column.set(text_column);
        review
    }

    /// Shows `files`. When only their flags changed, the rows stay and only their headers show the new state;
    /// otherwise the rows are built anew, keeping what the user opened and shut of files still there.
    pub fn update(&self, files: Vec<ReviewFile>) {
        let same = {
            let mut state = self.ivars().state.borrow_mut();
            let same = model::same_shape(&state.files, &files);
            if !same {
                state.shown = state.shown.carried(&state.files, &files);
                state.rows = model::rows(&files, &state.shown);
            }
            state.files = files;
            same
        };
        if same {
            self.reload_rows(|row| matches!(row, Row::File(_) | Row::Hunk(..)));
            return;
        }
        if let (Some(column), state) = (self.ivars().text_column.get(), self.ivars().state.borrow()) {
            let lines = state.files.iter().flat_map(|f| &f.diff.hunks).flat_map(|h| &h.lines);
            self.ivars().cells.fit(column, lines);
        }
        self.table().reloadData();
    }

    /// Lets the user change what is kept and looked through, or keeps the checkboxes as they are, as while the
    /// acceptance cannot happen.
    pub fn set_enabled(&self, enabled: bool) {
        {
            let mut state = self.ivars().state.borrow_mut();
            if state.enabled == enabled {
                return;
            }
            state.enabled = enabled;
        }
        self.reload_rows(|row| matches!(row, Row::File(_) | Row::Hunk(..)));
    }

    /// Whether every file is marked as looked through, which a review of a high risk class asks before acceptance.
    pub fn all_viewed(&self) -> bool {
        self.ivars().state.borrow().files.iter().all(|f| f.viewed)
    }

    fn table(&self) -> &NSTableView {
        self.ivars().table.get().expect("`new` builds the table")
    }

    fn row(&self, row: isize) -> Option<Row> {
        let state = self.ivars().state.borrow();
        usize::try_from(row).ok().and_then(|r| state.rows.get(r).copied())
    }

    fn line_kind(&self, row: isize) -> Option<ide_git::LineKind> {
        let Some(Row::Line(f, h, l)) = self.row(row) else {
            return None;
        };
        let state = self.ivars().state.borrow();
        Some(state.files.get(f)?.diff.hunks.get(h)?.lines.get(l)?.kind)
    }

    fn cell(&self, table: &NSTableView, column: Option<&NSTableColumn>, row: isize) -> Option<Retained<NSView>> {
        let state = self.ivars().state.borrow();
        let entry = *state.rows.get(usize::try_from(row).ok()?)?;
        let files = &state.files;
        let mtm = self.mtm();
        Some(match entry {
            Row::File(f) => {
                let file = files.get(f)?;
                let open = !state.shown.collapsed.contains(file.path());
                cells::file_header(self, file, f, open, state.enabled)
            }
            Row::Notice(f) => cells::notice(mtm, diff_view::notice(Some(&files.get(f)?.diff), false).unwrap_or("")),
            Row::Hunk(f, h) => cells::hunk_header(self, files.get(f)?, h, model::ordinal(files, f, h), state.enabled),
            Row::Note(f, h, n) => cells::note(mtm, files.get(f)?.hunks.get(h)?.notes.get(n)?, self.note_width()),
            Row::Line(f, h, l) => {
                let line = files.get(f)?.diff.hunks.get(h)?.lines.get(l)?;
                self.ivars().cells.cell(table, &column?.identifier().to_string(), line)
            }
            Row::More(f, h) => {
                let hidden = files.get(f)?.diff.hunks.get(h)?.lines.len().saturating_sub(HUNK_CAP);
                cells::more(self, model::ordinal(files, f, h), hidden)
            }
        })
    }

    fn height(&self, row: isize) -> f64 {
        match self.row(row) {
            Some(Row::File(_)) => FILE_HEIGHT,
            Some(Row::Notice(_)) => NOTICE_HEIGHT,
            Some(Row::Hunk(..)) => diff_view::HUNK_HEIGHT,
            Some(Row::More(..)) => MORE_HEIGHT,
            Some(Row::Note(f, h, n)) => {
                let state = self.ivars().state.borrow();
                let text = state
                    .files
                    .get(f)
                    .and_then(|file| file.hunks.get(h))
                    .and_then(|hunk| hunk.notes.get(n));
                text.map_or(NOTICE_HEIGHT, |text| self.note_height(text))
            }
            Some(Row::Line(..)) | None => self.ivars().cells.line_height(),
        }
    }

    /// The width a finding wraps at, from the review's own, which its table fills.
    fn note_width(&self) -> f64 {
        (self.bounds().size.width - cells::NOTE_LEADING - cells::NOTE_SYMBOL - cells::NOTE_CHROME).max(120.0)
    }

    fn note_height(&self, text: &str) -> f64 {
        let field = self.ivars().measure.get_or_init(|| cells::note_label(self.mtm(), ""));
        field.setStringValue(&ns(text));
        let bounds = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(self.note_width(), 100_000.0));
        let height = field.cell().map_or(16.0, |cell| cell.cellSizeForBounds(bounds).height);
        height.ceil() + 2.0 * cells::NOTE_PAD
    }

    /// The findings wrap anew at the new width.
    fn width_changed(&self) {
        let width = self.note_width();
        if (width - self.ivars().wrap.replace(width)).abs() < 0.5 || self.ivars().table.get().is_none() {
            return;
        }
        let notes = self.indexes(|row| matches!(row, Row::Note(..)));
        if notes.count() > 0 {
            self.table().noteHeightOfRowsWithIndexesChanged(&notes);
            self.reload_indexes(&notes);
        }
    }

    fn indexes(&self, matching: impl Fn(Row) -> bool) -> Retained<NSMutableIndexSet> {
        let indexes = NSMutableIndexSet::new();
        for (index, row) in self.ivars().state.borrow().rows.iter().enumerate() {
            if matching(*row) {
                indexes.addIndex(index);
            }
        }
        indexes
    }

    fn reload_indexes(&self, rows: &NSIndexSet) {
        let table = self.table();
        let columns = usize::try_from(table.numberOfColumns()).unwrap_or(0);
        table.reloadDataForRowIndexes_columnIndexes(
            rows,
            &NSIndexSet::indexSetWithIndexesInRange(NSRange::new(0, columns)),
        );
    }

    fn reload_rows(&self, matching: impl Fn(Row) -> bool) {
        let rows = self.indexes(matching);
        self.reload_indexes(&rows);
    }

    /// Brings the table's rows in line with the state, inserting and removing only the rows that changed.
    fn relayout(&self) {
        let (start, gone, come) = {
            let mut state = self.ivars().state.borrow_mut();
            let rows = model::rows(&state.files, &state.shown);
            let span = model::changed_span(&state.rows, &rows);
            state.rows = rows;
            span
        };
        let table = self.table();
        let none = NSTableViewAnimationOptions::EffectNone;
        table.beginUpdates();
        if gone > 0 {
            table.removeRowsAtIndexes_withAnimation(
                &NSIndexSet::indexSetWithIndexesInRange(NSRange::new(start, gone)),
                none,
            );
        }
        if come > 0 {
            table.insertRowsAtIndexes_withAnimation(
                &NSIndexSet::indexSetWithIndexesInRange(NSRange::new(start, come)),
                none,
            );
        }
        table.endUpdates();
    }

    /// Keeps or drops the hunk numbered `ordinal` across all files, as its checkbox does; whether it could.
    fn toggle_hunk(&self, ordinal: usize, accepted: bool) -> bool {
        let id = {
            let mut state = self.ivars().state.borrow_mut();
            if !state.enabled {
                return false;
            }
            let Some((f, h)) = model::at_ordinal(&state.files, ordinal) else {
                return false;
            };
            let Some(hunk) = state.files.get_mut(f).and_then(|file| file.hunks.get_mut(h)) else {
                return false;
            };
            hunk.accepted = accepted;
            hunk.id.clone()
        };
        self.reload_rows(|row| matches!(row, Row::Hunk(..)) && self.is_ordinal(row, ordinal));
        self.ivars().owner.hunk_toggled(&id, accepted);
        true
    }

    fn is_ordinal(&self, row: Row, ordinal: usize) -> bool {
        let Row::Hunk(f, h) = row else { return false };
        model::ordinal(&self.ivars().state.borrow().files, f, h) == ordinal
    }

    /// Marks file `f` as looked through, which shuts it, or takes that back, which opens it, as its checkbox does;
    /// whether it could.
    fn mark_viewed(&self, f: usize, viewed: bool) -> bool {
        let path = {
            let mut state = self.ivars().state.borrow_mut();
            if !state.enabled {
                return false;
            }
            let Some(file) = state.files.get_mut(f) else {
                return false;
            };
            file.viewed = viewed;
            let path = file.path().to_path_buf();
            if viewed {
                state.shown.collapsed.insert(path.clone());
            } else {
                state.shown.collapsed.remove(&path);
            }
            path
        };
        self.relayout();
        self.reload_rows(|row| row == Row::File(f));
        let header = self.ivars().state.borrow().rows.iter().position(|r| *r == Row::File(f));
        if viewed && let Some(index) = header {
            self.table().scrollRowToVisible(isize::try_from(index).unwrap_or(0));
        }
        self.ivars().owner.file_viewed(&path, viewed);
        true
    }

    /// Opens or shuts file `f`, as its disclosure does.
    fn set_open(&self, f: usize, open: bool) {
        {
            let mut state = self.ivars().state.borrow_mut();
            let Some(path) = state.files.get(f).map(|file| file.path().to_path_buf()) else {
                return;
            };
            if open {
                state.shown.collapsed.remove(&path);
            } else {
                state.shown.collapsed.insert(path);
            }
        }
        self.relayout();
    }

    /// Shows all lines of the long hunk numbered `ordinal`.
    fn show_full(&self, ordinal: usize) {
        {
            let mut state = self.ivars().state.borrow_mut();
            let Some((f, h)) = model::at_ordinal(&state.files, ordinal) else {
                return;
            };
            let Some(path) = state.files.get(f).map(|file| file.path().to_path_buf()) else {
                return;
            };
            state.shown.full.insert((path, h));
        }
        self.relayout();
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
