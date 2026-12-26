//! A review of two files: one with a finding and a hunk too long to show at once, and a binary one.

use std::cell::RefCell;
use std::rc::Rc;

use ide_git::{Change, FileDiff, Hunk, Line, LineKind};
use ide_ui_git::review::{ReviewDiff, ReviewFile, ReviewHunk, ReviewOwner};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, msg_send};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSControlStateValueOff, NSControlStateValueOn, NSScrollView, NSTableColumn,
    NSTableRowView, NSTableView, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSRect, NSSize};

/// How many lines of a hunk the review shows before its "more" row.
const CAP: usize = 300;

type Heard = Rc<RefCell<Vec<String>>>;

struct Owner(Heard);

impl ReviewOwner for Owner {
    fn hunk_toggled(&self, id: &str, accepted: bool) {
        self.0.borrow_mut().push(format!("hunk {id} {accepted}"));
    }

    fn file_viewed(&self, path: &std::path::Path, viewed: bool) {
        self.0.borrow_mut().push(format!("viewed {} {viewed}", path.display()));
    }
}

fn hunk(lines: usize) -> Hunk {
    Hunk {
        old_start: 1,
        old_count: 1,
        new_start: 1,
        new_count: 1,
        section: String::new(),
        lines: (0..lines)
            .map(|i| Line {
                kind: [LineKind::Context, LineKind::Added, LineKind::Removed][i % 3],
                old_number: Some(1),
                new_number: Some(1),
                content: b"let x = 1;".to_vec(),
                missing_newline: false,
            })
            .collect(),
    }
}

fn file(path: &str, hunks: Vec<Hunk>, entries: Vec<ReviewHunk>, binary: bool, viewed: bool) -> ReviewFile {
    let diff = FileDiff {
        old_path: Some(path.into()),
        new_path: Some(path.into()),
        change: Change::Modified,
        old_mode: None,
        new_mode: None,
        binary,
        hunks,
    };
    ReviewFile::new(diff, entries, viewed)
}

/// `a.rs` with a hunk of three lines and a finding, then one of `CAP + 2` lines; `b.png`, binary.
fn files() -> Vec<ReviewFile> {
    vec![
        file(
            "a.rs",
            vec![hunk(3), hunk(CAP + 2)],
            vec![
                ReviewHunk::new("a#0".into(), true, vec!["Warnung: x wird nie gelesen".into()]),
                ReviewHunk::new("a#1".into(), true, vec![]),
            ],
            false,
            false,
        ),
        file("b.png", vec![], vec![], true, false),
    ]
}

fn table_of(review: &ReviewDiff) -> Retained<NSTableView> {
    let scroll: Retained<NSScrollView> = review
        .subviews()
        .firstObject()
        .expect("the review holds its scroll view")
        .downcast()
        .expect("a scroll view");
    scroll
        .documentView()
        .expect("the scroll view shows the table")
        .downcast()
        .expect("a table")
}

/// The data source and delegate that shows the review's rows in `table`.
fn source(table: &NSTableView) -> Retained<AnyObject> {
    // SAFETY: Reading the table's data source on the main thread, where the table lives.
    unsafe { table.dataSource() }
        .expect("the review gives its table a source")
        .into()
}

fn rows(_review: &ReviewDiff, table: &NSTableView) -> isize {
    // SAFETY: The data source method the source implements, with arguments of its types.
    unsafe { msg_send![&*source(table), numberOfRowsInTableView: table] }
}

fn height(_review: &ReviewDiff, table: &NSTableView, row: isize) -> f64 {
    // SAFETY: The delegate method the source implements, with arguments of its types.
    unsafe { msg_send![&*source(table), tableView: table, heightOfRow: row] }
}

fn spans(_review: &ReviewDiff, table: &NSTableView, row: isize) -> bool {
    // SAFETY: The delegate method the source implements, with arguments of its types.
    unsafe { msg_send![&*source(table), tableView: table, isGroupRow: row] }
}

fn cell(
    _review: &ReviewDiff,
    table: &NSTableView,
    column: Option<&NSTableColumn>,
    row: isize,
) -> Option<Retained<NSView>> {
    // SAFETY: The delegate method the source implements, with arguments of its types.
    unsafe { msg_send![&*source(table), tableView: table, viewForTableColumn: column, row: row] }
}

/// Clicks a control of the review that carries `tag` and is on or off afterwards, as its action `name` says.
fn click(review: &ReviewDiff, mtm: MainThreadMarker, name: &str, tag: isize, on: bool) {
    let button = NSButton::new(mtm);
    // SAFETY: A plain window, which its owner here releases, not its closing.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::ZERO,
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            true,
        );
        window.setReleasedWhenClosed(false);
        window
    };
    window.setContentView(Some(&button));
    button.setTag(tag);
    button.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    let sender: Option<&AnyObject> = Some(&button);
    // SAFETY: The action methods the review implements, each taking its sender.
    unsafe {
        match name {
            "hunk" => msg_send![review, ideReviewHunk: sender],
            "viewed" => msg_send![review, ideReviewViewed: sender],
            "disclose" => msg_send![review, ideReviewDisclose: sender],
            _ => msg_send![review, ideReviewMore: sender],
        }
    }
}

/// The rows a review of [`files`] shows, as heights and the views of their cells tell them apart.
fn rows_tell_their_kinds(review: &ReviewDiff, table: &NSTableView) {
    let text = table
        .tableColumns()
        .lastObject()
        .expect("the table has its text column");
    assert_eq!(
        rows(review, table),
        310,
        "a.rs: header, hunk, finding, 3 lines, hunk, CAP lines, more; b.png: 2"
    );
    assert_eq!(table.numberOfRows(), 310);
    assert_eq!(height(review, table, 0), 34.0, "a file's header");
    assert_eq!(
        height(review, table, 307),
        30.0,
        "the row that shows the rest of a long hunk"
    );
    assert_eq!(height(review, table, 309), 28.0, "the notice of a binary file");
    for row in [1, 2, 4, 1000] {
        assert!(height(review, table, row) > 0.0, "row {row} has a height");
    }
    assert!(spans(review, table, 0) && spans(review, table, 2) && spans(review, table, 307));
    assert!(!spans(review, table, 4), "a line fills the columns");
    assert!(!spans(review, table, -1));
    for row in [0, 1, 2, 3, 4, 6, 307, 308, 309] {
        assert!(cell(review, table, Some(&*text), row).is_some(), "row {row} has a cell");
    }
    for column in table.tableColumns().iter() {
        assert!(
            cell(review, table, Some(&*column), 5).is_some(),
            "each column of a line has a cell"
        );
    }
    assert!(cell(review, table, None, 4).is_none(), "a line needs its column");
    assert!(cell(review, table, Some(&*text), 310).is_none());
    let mtm = review.mtm();
    for row in [3isize, 4, 5, 0] {
        let view = NSTableRowView::new(mtm);
        // SAFETY: The delegate method the source implements, with arguments of its types.
        let _: () = unsafe { msg_send![&*source(table), tableView: table, didAddRowView: &*view, forRow: row] };
    }
    review.setFrameSize(NSSize::new(900.0, 600.0));
    assert!(height(review, table, 2) > 0.0, "a finding wraps at the new width");
}

/// Shows the long hunk in full, then shuts and opens `a.rs` and marks both files as looked through.
fn clicks_change_the_rows(review: &ReviewDiff, table: &NSTableView, heard: &Heard) {
    let mtm = review.mtm();
    click(review, mtm, "hunk", 0, false);
    assert_eq!(*heard.borrow(), ["hunk a#0 false"]);
    click(review, mtm, "more", 1, true);
    assert_eq!(rows(review, table), 311, "the more row gives way to the last two lines");
    assert_eq!(table.numberOfRows(), 311);
    assert_eq!(height(review, table, 310), 28.0, "b.png's notice moved down");
    click(review, mtm, "disclose", 0, false);
    assert_eq!(rows(review, table), 3, "a shut a.rs shows its header alone");
    click(review, mtm, "disclose", 0, true);
    assert_eq!(rows(review, table), 311, "the long hunk stays in full");
    click(review, mtm, "viewed", 1, true);
    assert_eq!(rows(review, table), 310, "a file looked through shuts");
    assert!(!review.all_viewed());
    click(review, mtm, "viewed", 0, true);
    assert_eq!(rows(review, table), 2);
    assert!(review.all_viewed());
    click(review, mtm, "viewed", 0, false);
    assert_eq!(rows(review, table), 310);
    assert!(!review.all_viewed());
    assert_eq!(
        *heard.borrow(),
        [
            "hunk a#0 false",
            "viewed b.png true",
            "viewed a.rs true",
            "viewed a.rs false"
        ]
    );
}

/// While the acceptance cannot happen, the checkboxes do nothing.
fn a_disabled_review_refuses_clicks(review: &ReviewDiff, table: &NSTableView, heard: &Heard) {
    let mtm = review.mtm();
    let before = heard.borrow().len();
    review.set_enabled(false);
    review.set_enabled(false);
    click(review, mtm, "hunk", 1, false);
    click(review, mtm, "viewed", 0, true);
    assert_eq!(heard.borrow().len(), before);
    assert_eq!(rows(review, table), 310);
    review.set_enabled(true);
}

/// New flags keep the rows; new files keep what was shut of those still there and shut new ones looked through.
fn updates_carry_what_was_shown(review: &ReviewDiff, table: &NSTableView, heard: &Heard) {
    let mtm = review.mtm();
    let mut flagged = files();
    flagged[1] = file("b.png", vec![], vec![], true, true);
    flagged[0] = file(
        "a.rs",
        vec![hunk(3), hunk(CAP + 2)],
        vec![
            ReviewHunk::new("a#0".into(), false, vec!["Warnung: x wird nie gelesen".into()]),
            ReviewHunk::new("a#1".into(), true, vec![]),
        ],
        false,
        false,
    );
    review.update(flagged);
    assert_eq!(rows(review, table), 310, "flags alone keep the rows");
    assert!(!review.all_viewed());
    let c = file(
        "c.rs",
        vec![hunk(1)],
        vec![ReviewHunk::new("c#0".into(), true, vec![])],
        false,
        true,
    );
    review.update(vec![file("b.png", vec![], vec![], true, false), c]);
    assert_eq!(
        rows(review, table),
        2,
        "b.png stays shut and c.rs comes shut, looked through"
    );
    assert_eq!(table.numberOfRows(), 2);
    click(review, mtm, "disclose", 1, true);
    assert_eq!(rows(review, table), 4, "c.rs: header, hunk and its line");
    let before = heard.borrow().len();
    click(review, mtm, "more", 5, true);
    click(review, mtm, "hunk", 9, true);
    click(review, mtm, "disclose", 7, false);
    click(review, mtm, "viewed", 7, true);
    assert_eq!(rows(review, table), 4, "controls of rows that are gone do nothing");
    assert_eq!(heard.borrow().len(), before);
    // SAFETY: The action method the review implements, without a sender.
    let _: () = unsafe { msg_send![review, ideReviewHunk: None::<&AnyObject>] };
    assert_eq!(heard.borrow().len(), before);
}

pub(crate) fn run(mtm: MainThreadMarker) {
    let heard = Heard::default();
    let review = ReviewDiff::new(mtm, Box::new(Owner(heard.clone())));
    assert!(review.all_viewed(), "an empty review has nothing left to look through");
    review.update(files());
    let table = table_of(&review);
    rows_tell_their_kinds(&review, &table);
    clicks_change_the_rows(&review, &table, &heard);
    a_disabled_review_refuses_clicks(&review, &table, &heard);
    updates_carry_what_was_shown(&review, &table, &heard);
}
