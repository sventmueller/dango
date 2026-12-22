//! Dragging rows into another order: what a drag carries, where a drop may land and what it moves, the Terminal
//! keeping its place at the top, and the points the self-test's mouse drags between.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

use ide_ui_workspaces::Workspace;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSDragOperation, NSPasteboard, NSPasteboardItem, NSTableView, NSTableViewDropOperation};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};

use crate::fixture::{Fixture, Heard, terminal, texts, workspace};

/// The pasteboard type of a dragged row.
const ROW_TYPE: &str = "term.sidebar.workspace";

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Drag` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SidebarTestDrag"]
    #[ivars = Retained<NSPasteboard>]
    /// A drag as far as the table's data source reads one: its pasteboard.
    struct Drag;

    unsafe impl NSObjectProtocol for Drag {}

    // Not declared as `NSDraggingInfo`, whose required methods objc2 checks; the data source asks for the pasteboard alone.
    impl Drag {
        #[unsafe(method_id(draggingPasteboard))]
        fn dragging_pasteboard(&self) -> Retained<NSPasteboard> {
            self.ivars().clone()
        }
    }
);

impl Drag {
    /// A drag of workspace `id`'s row, or of something else without one.
    fn new(mtm: MainThreadMarker, id: Option<u64>) -> Retained<Drag> {
        let pasteboard = NSPasteboard::pasteboardWithUniqueName();
        pasteboard.clearContents();
        let (text, kind) = match id {
            Some(id) => (id.to_string(), ROW_TYPE),
            None => ("text".to_string(), "public.utf8-plain-text"),
        };
        pasteboard.setString_forType(&NSString::from_str(&text), &NSString::from_str(kind));
        let this = Self::alloc(mtm).set_ivars(pasteboard);
        // SAFETY: NSObject's designated initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

pub(crate) fn run(mtm: MainThreadMarker) {
    let fixture = Fixture::new(mtm);
    let rows: Vec<Workspace> = vec![
        terminal(1),
        workspace(2, "dango", "Repos/dango", None),
        workspace(3, "notes", "notes", None),
        workspace(4, "tapa", "Repos/tapa", None),
    ];
    fixture.show(&rows, Some(2));
    assert!(
        writer(&fixture, 1).is_none(),
        "rows do not drag before the app orders them"
    );
    assert!(
        fixture.sidebar.drop_row(4, 1),
        "the app's own move works without a drag"
    );
    assert!(
        fixture.take().is_empty(),
        "nobody hears a move before the app orders rows"
    );
    fixture.show(&rows, Some(2));

    fixture.listen();
    let registered = fixture.table.registeredDraggedTypes();
    assert!(
        registered.iter().any(|kind| kind.to_string() == ROW_TYPE),
        "the table takes dragged rows"
    );
    carried(&fixture);
    dropped(&fixture, mtm);
    moved(&fixture);
    points(&fixture);
}

/// A row's drag carries its workspace's id, the Terminal's and the one being renamed carry nothing.
fn carried(fixture: &Fixture) {
    let item = writer(fixture, 2).expect("a workspace's row drags");
    assert_eq!(
        item.stringForType(&NSString::from_str(ROW_TYPE))
            .map(|id| id.to_string()),
        Some("3".to_string()),
        "the drag carries the workspace's id"
    );
    assert!(writer(fixture, 0).is_none(), "the Terminal keeps its place");
    assert!(writer(fixture, 9).is_none(), "nothing past the rows drags");
    fixture.sidebar.begin_rename(2);
    assert!(
        writer(fixture, 1).is_none(),
        "a row whose name is being typed does not drag"
    );
    fixture.end_editing();
    assert!(writer(fixture, 1).is_some());
    assert!(fixture.take().is_empty());
}

/// A drop lands between rows below the Terminal and moves the row there.
fn dropped(fixture: &Fixture, mtm: MainThreadMarker) {
    let drag = Drag::new(mtm, Some(4));
    let other = Drag::new(mtm, None);
    assert_eq!(
        validate(fixture, &other, 1, NSTableViewDropOperation::Above),
        NSDragOperation::None
    );
    assert!(!accept(fixture, &other, 1), "what is no row is not taken");
    assert_eq!(
        validate(fixture, &drag, 0, NSTableViewDropOperation::On),
        NSDragOperation::Move,
        "a row may land, moved below the Terminal"
    );
    assert_eq!(
        validate(fixture, &drag, 2, NSTableViewDropOperation::Above),
        NSDragOperation::Move
    );
    assert!(accept(fixture, &drag, 0), "a drop on the Terminal lands below it");
    assert_eq!(fixture.take(), [Heard::Moved(4, 1)]);
    assert_eq!(names(fixture), ["Terminal", "tapa", "dango", "notes"]);
}

/// Moves to every kind of place, and none for a row that stays or a workspace that is gone.
fn moved(fixture: &Fixture) {
    assert!(fixture.sidebar.drop_row(2, 4), "to the end");
    assert_eq!(fixture.take(), [Heard::Moved(2, 3)]);
    assert_eq!(names(fixture), ["Terminal", "tapa", "notes", "dango"]);
    assert!(fixture.sidebar.drop_row(2, 0), "up, kept below the Terminal");
    assert_eq!(fixture.take(), [Heard::Moved(2, 1)]);
    assert_eq!(names(fixture), ["Terminal", "dango", "tapa", "notes"]);
    assert!(fixture.sidebar.drop_row(2, 2), "a row dropped right below itself stays");
    assert!(fixture.take().is_empty(), "and nobody hears of it");
    assert!(
        !fixture.sidebar.drop_row(99, 1),
        "a workspace that is gone does not move"
    );
}

/// The self-test's mouse finds a row's middle, and its top above its bottom in the window.
fn points(fixture: &Fixture) {
    let first = fixture.sidebar.row_point(0, 0.5).expect("the first row has a place");
    let second = fixture.sidebar.row_point(1, 0.5).expect("the second row has a place");
    assert!(
        second.y < first.y,
        "the second row is below the first: {first:?} {second:?}"
    );
    let (top, bottom) = (
        fixture.sidebar.row_point(0, 0.05).expect("a point"),
        fixture.sidebar.row_point(0, 0.95).expect("a point"),
    );
    assert!(top.y > bottom.y, "a row's top is above its bottom");
    assert!((first.x - second.x).abs() < 0.5, "both in the middle of the column");
}

/// What a drag of table row `row` would carry.
fn writer(fixture: &Fixture, row: isize) -> Option<Retained<NSPasteboardItem>> {
    // SAFETY: The table data source's method, with the sidebar's own table and a row number; it hands back a
    // pasteboard item or nil.
    unsafe { msg_send![&*fixture.source(), tableView: &*fixture.table, pasteboardWriterForRow: row] }
}

fn validate(fixture: &Fixture, drag: &Drag, row: isize, operation: NSTableViewDropOperation) -> NSDragOperation {
    let info: &AnyObject = drag;
    let table: &NSTableView = &fixture.table;
    // SAFETY: The table data source's method, with the sidebar's own table, a drag and a place in it.
    unsafe {
        msg_send![&*fixture.source(), tableView: table, validateDrop: info, proposedRow: row, proposedDropOperation: operation]
    }
}

fn accept(fixture: &Fixture, drag: &Drag, row: isize) -> bool {
    let info: &AnyObject = drag;
    let table: &NSTableView = &fixture.table;
    // SAFETY: The table data source's method, with the sidebar's own table, a drag and a place in it.
    unsafe {
        msg_send![&*fixture.source(), tableView: table, acceptDrop: info, row: row, dropOperation: NSTableViewDropOperation::Above]
    }
}

/// The names the rows show, top to bottom.
fn names(fixture: &Fixture) -> Vec<String> {
    (0..usize::try_from(fixture.table.numberOfRows()).unwrap_or(0))
        .map(|at| texts(&fixture.cell(at)).into_iter().next().unwrap_or_default())
        .collect()
}
