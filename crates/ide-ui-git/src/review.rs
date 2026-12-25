//! The review of a diff before it is accepted (E224): its files in order, each under a header that collapses it and
//! marks it as looked through, and in each file its hunks, each with a checkbox that keeps or drops it, the checker's
//! findings about its lines and its lines as the diff tab shows them.

mod cells;
mod model;
mod state;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dispatch2::MainThreadBound;
use ide_git::FileDiff;
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSButton, NSColor, NSControlStateValueOn, NSTableColumn, NSTableRowView, NSTableView, NSTableViewAnimationOptions,
    NSTextField, NSView,
};
use objc2_foundation::{NSIndexSet, NSMutableIndexSet, NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize};
use splat_i18n::t;

use crate::diff_view::{self, LineCells};
use crate::inline::{self, Inline};
use ide_ui_common::source::{TableRows, TableSource};
use ide_ui_common::ui_size::scaled;
use ide_ui_common::util::{Observation, guarded, main_soon, ns, pin_edges, spawn};
use model::{HUNK_CAP, Row};
pub use model::{ReviewFile, ReviewHunk};
use state::State;

const FILE_HEIGHT: f64 = 34.0;
const NOTICE_HEIGHT: f64 = 28.0;
const MORE_HEIGHT: f64 = 30.0;
/// Up to this many lines the marks inside them are made on the main thread, before the rows show.
const MARK_AT_ONCE: usize = 600;
const MARK_AT_ONCE_TIME: Duration = Duration::from_millis(20);

/// What a [`ReviewDiff`] tells the one who shows it. The review keeps it as long as it lives, so it should reach its
/// owner weakly or by an id.
pub trait ReviewOwner {
    /// The user checked the hunk `id`, which keeps it, or unchecked it, which drops it on acceptance.
    fn hunk_toggled(&self, id: &str, accepted: bool);
    /// The user marked the file at `path` as looked through, or took that back.
    fn file_viewed(&self, path: &Path, viewed: bool);
    /// Hunk `h` of `diff` as an editable excerpt of its file, which a double click on the hunk asks for; `None` keeps
    /// its lines, as where the owner makes no excerpts.
    fn excerpt(&self, diff: &FileDiff, h: usize) -> Option<ReviewExcerpt> {
        let _ = (diff, h);
        None
    }
    /// Whether the excerpt `view` may close, told to `then` once known, as after the owner asked the user about its
    /// unsaved changes and a save the user chose ended.
    fn excerpt_closing(&self, view: &NSView, then: Box<dyn FnOnce(bool)>) {
        let _ = view;
        then(true);
    }
    /// The review let go of the excerpt `view`, which closed or whose hunk is gone; its unsaved changes must not be
    /// lost.
    fn excerpt_closed(&self, view: &NSView) {
        let _ = view;
    }
}

/// An excerpt of a hunk's file that its owner made for the review.
pub struct ReviewExcerpt {
    pub view: Retained<NSView>,
    /// How tall it stands in the review; after a change of the text size its `intrinsicContentSize` says it anew.
    pub height: f64,
}

pub struct ReviewIvars {
    owner: Box<dyn ReviewOwner>,
    table: OnceCell<Retained<NSTableView>>,
    text_column: OnceCell<Retained<NSTableColumn>>,
    cells: RefCell<LineCells>,
    font_watch: OnceCell<Observation>,
    /// Counts the diffs shown, so that marks made for an older one are dropped.
    generation: Cell<u64>,
    /// The label that measures a finding's height.
    measure: OnceCell<Retained<NSTextField>>,
    /// The width the findings wrap at.
    wrap: Cell<f64>,
    state: RefCell<State>,
    /// The excerpts open in place of hunks' lines, by file and hunk.
    excerpts: RefCell<HashMap<(PathBuf, usize), ReviewExcerpt>>,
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

        #[unsafe(method(ideReviewOpenExcerpt:))]
        fn open_excerpt_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_excerpt(self.table().clickedRow()));
        }

        #[unsafe(method(ideReviewCloseExcerpt:))]
        fn close_excerpt_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some((tag, _)) = control(sender) {
                    self.close_excerpt(tag);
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
            cells: RefCell::new(LineCells::new(crate::host::diff_font_size())),
            font_watch: OnceCell::new(),
            generation: Cell::new(0),
            measure: OnceCell::new(),
            wrap: Cell::new(0.0),
            state: RefCell::new(State::default()),
            excerpts: RefCell::new(HashMap::new()),
        };
        let frame = ide_ui_common::style::START_FRAME;
        // SAFETY: NSView's designated initializer, called once on the newly allocated object.
        let review: Retained<ReviewDiff> =
            unsafe { msg_send![super(ReviewDiff::alloc(mtm).set_ivars(ivars)), initWithFrame: frame] };
        let (scroll, table, text_column) = diff_view::line_table(mtm, t("Zu prüfende Änderungen"));
        table.setFloatsGroupRows(false);
        TableSource::attach(&table, &*review, review_rows());
        ide_ui_common::util::set_double_action(&table, &review, objc2::sel!(ideReviewOpenExcerpt:));
        review.addSubview(&scroll);
        pin_edges(&scroll, &review);
        review.ivars().cells.borrow().size_columns(&table);
        ide_ui_common::ui_size::follow_row_heights(&table);
        let _ = review.ivars().table.set(table);
        let _ = review.ivars().text_column.set(text_column);
        let watch = diff_view::follow_font(mtm, &review, crate::host::diff_font_size, ReviewDiff::take_cells);
        let _ = review.ivars().font_watch.set(watch);
        review
    }

    /// Shows `files`. When only their flags changed, the rows stay and only their headers show the new state;
    /// otherwise the rows are built anew, keeping what the user opened and shut of files still there.
    pub fn update(&self, files: Vec<ReviewFile>) {
        let same = self.ivars().state.borrow_mut().update(files);
        if same {
            self.reload_rows(|row| matches!(row, Row::File(_) | Row::Hunk(..) | Row::Notice(_)));
            return;
        }
        let open = self.ivars().state.borrow().shown.excerpts.clone();
        let gone: Vec<Retained<NSView>> = {
            let mut excerpts = self.ivars().excerpts.borrow_mut();
            let keys: Vec<(PathBuf, usize)> = excerpts.keys().filter(|key| !open.contains(*key)).cloned().collect();
            keys.iter()
                .filter_map(|key| excerpts.remove(key))
                .map(|e| e.view)
                .collect()
        };
        for view in gone {
            self.ivars().owner.excerpt_closed(&view);
        }
        self.fit_text_column();
        self.mark_lines();
        self.table().reloadData();
    }

    fn fit_text_column(&self) {
        if let (Some(column), state) = (self.ivars().text_column.get(), self.ivars().state.borrow()) {
            let lines = state.files.iter().flat_map(|f| &f.diff.hunks).flat_map(|h| &h.lines);
            self.ivars().cells.borrow().fit(column, lines);
        }
    }

    /// Shows the lines in `cells`, made for the new size of a diff's text.
    fn take_cells(&self, cells: LineCells) {
        cells.size_columns(self.table());
        self.ivars().cells.replace(cells);
        self.fit_text_column();
        for excerpt in self.ivars().excerpts.borrow_mut().values_mut() {
            let height = excerpt.view.intrinsicContentSize().height;
            if height > 0.0 {
                excerpt.height = height;
            }
        }
        diff_view::rebuild(self.table());
    }

    /// Makes the marks inside the lines: at once for a small diff, on a thread of its own for a large one, whose
    /// answer only counts while no newer diff came.
    fn mark_lines(&self) {
        let generation = self.ivars().generation.get().wrapping_add(1);
        self.ivars().generation.set(generation);
        let mut state = self.ivars().state.borrow_mut();
        state.inline.clear();
        let lines: usize = state
            .files
            .iter()
            .flat_map(|f| &f.diff.hunks)
            .map(|h| h.lines.len())
            .sum();
        if lines <= MARK_AT_ONCE {
            let deadline = Instant::now() + MARK_AT_ONCE_TIME;
            let marks = state.files.iter().map(|f| Inline::of(&f.diff, deadline)).collect();
            state.inline = marks;
            return;
        }
        let diffs: Vec<FileDiff> = state.files.iter().map(|f| f.diff.clone()).collect();
        drop(state);
        let review = MainThreadBound::new(Weak::from(self), self.mtm());
        let started = spawn("review marks", move || {
            let deadline = Instant::now() + inline::BUDGET;
            let marks: Vec<Inline> = diffs.iter().map(|diff| Inline::of(diff, deadline)).collect();
            main_soon(move || {
                let Some(mtm) = ide_core::main_thread::marker() else {
                    return;
                };
                if let Some(review) = review.into_inner(mtm).load() {
                    review.marked(generation, marks);
                }
            });
        });
        if let Err(why) = started {
            ide_core::diag::report("marking the lines of a review", why.0);
        }
    }

    fn marked(&self, generation: u64, marks: Vec<Inline>) {
        if generation != self.ivars().generation.get() {
            return;
        }
        self.ivars().state.borrow_mut().inline = marks;
        self.table().reloadData();
    }

    /// Lets the user change what is kept and looked through, or keeps the checkboxes as they are, as while the
    /// acceptance cannot happen.
    pub fn set_enabled(&self, enabled: bool) {
        if !self.ivars().state.borrow_mut().set_enabled(enabled) {
            return;
        }
        self.reload_rows(|row| matches!(row, Row::File(_) | Row::Hunk(..) | Row::Notice(_)));
    }

    /// Whether every file is marked as looked through, which a review of a high risk class asks before acceptance.
    pub fn all_viewed(&self) -> bool {
        self.ivars().state.borrow().all_viewed()
    }

    #[expect(
        clippy::expect_used,
        reason = "the review builds its table when it is made, before anything calls this"
    )]
    fn table(&self) -> &NSTableView {
        self.ivars().table.get().expect("`new` builds the table")
    }

    fn row(&self, row: isize) -> Option<Row> {
        self.ivars().state.borrow().row(row)
    }

    fn line_kind(&self, row: isize) -> Option<ide_git::LineKind> {
        self.ivars().state.borrow().line_kind(row)
    }

    /// Tints the row view of a line at `row` as its kind, and a moved line apart.
    fn tint_row(&self, view: &NSTableRowView, row: isize) {
        if let Some(kind) = self.line_kind(row) {
            let moved = self
                .ivars()
                .state
                .borrow()
                .mark(row)
                .is_some_and(|mark| mark.moved.is_some());
            let color = diff_view::background(kind, moved).unwrap_or_else(NSColor::clearColor);
            view.setBackgroundColor(&color);
        }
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
            Row::Notice(f) => {
                let file = files.get(f)?;
                let text = diff_view::notice(Some(&file.diff), false).unwrap_or("");
                if model::slots(file) == 1 {
                    cells::whole_file_notice(self, file, text, model::ordinal(files, f, 0), state.enabled)
                } else {
                    cells::notice(mtm, text)
                }
            }
            Row::Hunk(f, h) => {
                let flags = (state.enabled, state.has_excerpt(f, h));
                cells::hunk_header(self, files.get(f)?, h, model::ordinal(files, f, h), flags)
            }
            Row::Excerpt(f, h) => {
                let key = (files.get(f)?.path().to_path_buf(), h);
                self.ivars().excerpts.borrow().get(&key)?.view.clone()
            }
            Row::Note(f, h, n) => cells::note(mtm, files.get(f)?.hunks.get(h)?.notes.get(n)?, self.note_width()),
            Row::Line(f, h, l) => {
                let line = files.get(f)?.diff.hunks.get(h)?.lines.get(l)?;
                let mark = state.inline.get(f).and_then(|marks| marks.get(h, l));
                self.ivars()
                    .cells
                    .borrow()
                    .cell(table, &column?.identifier().to_string(), line, mark)
            }
            Row::More(f, h) => {
                let hidden = files.get(f)?.diff.hunks.get(h)?.lines.len().saturating_sub(HUNK_CAP);
                cells::more(self, model::ordinal(files, f, h), hidden)
            }
        })
    }

    fn height(&self, row: isize) -> f64 {
        match self.row(row) {
            Some(Row::File(_)) => scaled(FILE_HEIGHT),
            Some(Row::Notice(_)) => scaled(NOTICE_HEIGHT),
            Some(Row::Hunk(..)) => scaled(diff_view::HUNK_HEIGHT),
            Some(Row::More(..)) => scaled(MORE_HEIGHT),
            Some(Row::Excerpt(f, h)) => {
                let state = self.ivars().state.borrow();
                let key = state.files.get(f).map(|file| (file.path().to_path_buf(), h));
                let excerpts = self.ivars().excerpts.borrow();
                key.and_then(|key| excerpts.get(&key).map(|e| e.height))
                    .unwrap_or(scaled(MORE_HEIGHT))
            }
            Some(Row::Note(f, h, n)) => {
                let state = self.ivars().state.borrow();
                state
                    .note(f, h, n)
                    .map_or(scaled(NOTICE_HEIGHT), |text| self.note_height(text))
            }
            Some(Row::Line(..)) | None => self.ivars().cells.borrow().line_height(),
        }
    }

    /// The width a finding wraps at, from the review's own, which its table fills.
    fn note_width(&self) -> f64 {
        (self.bounds().size.width - scaled(cells::NOTE_LEADING + cells::NOTE_SYMBOL + cells::NOTE_CHROME)).max(120.0)
    }

    fn note_height(&self, text: &str) -> f64 {
        let field = self.ivars().measure.get_or_init(|| cells::note_label(self.mtm(), ""));
        field.setFont(Some(&cells::note_font()));
        field.setStringValue(&ns(text));
        let bounds = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(self.note_width(), 100_000.0));
        let height = field.cell().map_or(16.0, |cell| cell.cellSizeForBounds(bounds).height);
        height.ceil() + 2.0 * scaled(cells::NOTE_PAD)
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
        let (start, gone, come) = self.ivars().state.borrow_mut().relayout();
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
        let Some(id) = self.ivars().state.borrow_mut().toggle_hunk(ordinal, accepted) else {
            return false;
        };
        self.reload_rows(|row| matches!(row, Row::Hunk(..) | Row::Notice(_)) && self.is_ordinal(row, ordinal));
        self.ivars().owner.hunk_toggled(&id, accepted);
        true
    }

    fn is_ordinal(&self, row: Row, ordinal: usize) -> bool {
        self.ivars().state.borrow().is_ordinal(row, ordinal)
    }

    /// Marks file `f` as looked through, which shuts it, or takes that back, which opens it, as its checkbox does;
    /// whether it could.
    fn mark_viewed(&self, f: usize, viewed: bool) -> bool {
        let Some(path) = self.ivars().state.borrow_mut().mark_viewed(f, viewed) else {
            return false;
        };
        self.relayout();
        self.reload_rows(|row| row == Row::File(f));
        let header = self.ivars().state.borrow().header_of(f);
        if viewed && let Some(index) = header {
            self.table().scrollRowToVisible(isize::try_from(index).unwrap_or(0));
        }
        self.ivars().owner.file_viewed(&path, viewed);
        true
    }

    /// Opens or shuts file `f`, as its disclosure does.
    fn set_open(&self, f: usize, open: bool) {
        if self.ivars().state.borrow_mut().set_open(f, open) {
            self.relayout();
        }
    }

    /// Opens the hunk of table row `row` as an excerpt its owner makes, in place of its lines.
    fn open_excerpt(&self, row: isize) {
        let (f, h, diff) = {
            let state = self.ivars().state.borrow();
            let Some((f, h)) = state.hunk_at(row) else { return };
            if state.has_excerpt(f, h) {
                return;
            }
            let Some(file) = state.files.get(f) else { return };
            (f, h, file.diff.clone())
        };
        let Some(excerpt) = self.ivars().owner.excerpt(&diff, h) else {
            return;
        };
        let Some(path) = self.ivars().state.borrow_mut().set_excerpt(f, h, true) else {
            return;
        };
        self.ivars().excerpts.borrow_mut().insert((path, h), excerpt);
        self.relayout();
        self.reload_rows(|row| row == Row::Hunk(f, h));
    }

    /// Shuts the excerpt of the hunk numbered `ordinal`, as its button does, once its owner lets it, which may be
    /// after a save.
    fn close_excerpt(&self, ordinal: usize) {
        let Some((f, h)) = model::at_ordinal(&self.ivars().state.borrow().files, ordinal) else {
            return;
        };
        let Some(path) = self
            .ivars()
            .state
            .borrow()
            .files
            .get(f)
            .map(|file| file.path().to_path_buf())
        else {
            return;
        };
        let key = (path, h);
        let Some(view) = self.ivars().excerpts.borrow().get(&key).map(|e| e.view.clone()) else {
            return;
        };
        let review = Weak::from(self);
        let asked = view.clone();
        let then = Box::new(move |may: bool| {
            if may && let Some(review) = review.load() {
                review.excerpt_gone(&key, &asked);
            }
        });
        self.ivars().owner.excerpt_closing(&view, then);
    }

    /// The excerpt `view` at `key` closed: its hunk shows its lines again, if the excerpt is still there.
    fn excerpt_gone(&self, key: &(PathBuf, usize), view: &NSView) {
        let removed = {
            let mut excerpts = self.ivars().excerpts.borrow_mut();
            let same = excerpts.get(key).is_some_and(|e| std::ptr::eq(&*e.view, view));
            same.then(|| excerpts.remove(key)).flatten()
        };
        let Some(removed) = removed else { return };
        self.ivars().owner.excerpt_closed(&removed.view);
        let at = {
            let state = self.ivars().state.borrow();
            let f = state.files.iter().position(|file| file.path() == key.0);
            f.map(|f| (f, key.1))
        };
        if let Some((f, h)) = at {
            self.ivars().state.borrow_mut().set_excerpt(f, h, false);
            self.relayout();
            self.reload_rows(|row| row == Row::Hunk(f, h));
        }
    }

    /// Lets go of every excerpt, as when the review goes; unsaved changes are its owner's to keep.
    pub fn release_excerpts(&self) {
        let views: Vec<Retained<NSView>> = self
            .ivars()
            .excerpts
            .borrow_mut()
            .drain()
            .map(|(_, e)| e.view)
            .collect();
        self.ivars().state.borrow_mut().shown.excerpts.clear();
        for view in views {
            self.ivars().owner.excerpt_closed(&view);
        }
        if self.ivars().table.get().is_some() {
            self.relayout();
        }
    }

    /// The excerpts open in the review.
    pub fn excerpt_views(&self) -> Vec<Retained<NSView>> {
        self.ivars()
            .excerpts
            .borrow()
            .values()
            .map(|e| e.view.clone())
            .collect()
    }

    /// Shows all lines of the long hunk numbered `ordinal`.
    fn show_full(&self, ordinal: usize) {
        if self.ivars().state.borrow_mut().show_full(ordinal) {
            self.relayout();
        }
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;

/// The rows of the review's table: files, notices, hunks and their lines, none of which the user selects.
fn review_rows() -> TableRows<ReviewDiff> {
    TableRows::new(
        |review: &ReviewDiff, _| review.ivars().state.borrow().rows.len(),
        |review, table, column, row| review.cell(table, column, row.cast_signed()),
    )
    .group_rows(|review, _, row| review.row(row.cast_signed()).is_some_and(Row::spans))
    .heights(|review, _, row| review.height(row.cast_signed()))
    .selectable(|_, _, _| false)
    .on_row_added(|review, view, row| review.tint_row(view, row.cast_signed()))
}
