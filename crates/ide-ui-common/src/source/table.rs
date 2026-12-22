//! The data source and delegate of a table view, from a row count and a cell per row.

use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject, Sel};
use objc2::{ClassType, DefinedClass, DowncastTarget, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControlTextEditingDelegate, NSDragOperation, NSDraggingInfo, NSPasteboardWriting, NSTableColumn, NSTableRowView,
    NSTableView, NSTableViewDataSource, NSTableViewDelegate, NSTableViewDropOperation, NSView,
};
use objc2_foundation::{NSArray, NSNotification, NSObjectProtocol, NSSortDescriptor};

use crate::util::guarded;

type PerRow<T, R> = Box<dyn Fn(&T, &NSTableView, usize) -> R>;
type Cell<T> = Box<dyn Fn(&T, &NSTableView, Option<&NSTableColumn>, usize) -> Option<Retained<NSView>>>;
type Writer = Option<Retained<ProtocolObject<dyn NSPasteboardWriting>>>;
type Validate<T> = Box<
    dyn Fn(&T, &NSTableView, &ProtocolObject<dyn NSDraggingInfo>, isize, NSTableViewDropOperation) -> NSDragOperation,
>;
type Accept<T> = Box<dyn Fn(&T, &NSTableView, &ProtocolObject<dyn NSDraggingInfo>, isize) -> bool>;
type Count<T> = Box<dyn Fn(&T, &NSTableView) -> usize>;
type Selection<T> = Box<dyn Fn(&T)>;
type Sorted<T> = Box<dyn Fn(&T, &NSTableView)>;
type Added<T> = Box<dyn Fn(&T, &NSTableRowView, usize)>;
type Drag<T> = (PerRow<T, Writer>, Validate<T>, Accept<T>);

/// What a table view shows of its owner `T`: how many rows and each row's cell, and what else the owner answers.
pub struct TableRows<T> {
    count: Count<T>,
    cell: Cell<T>,
    selection: Option<Selection<T>>,
    sorted: Option<Sorted<T>>,
    group: Option<PerRow<T, bool>>,
    height: Option<PerRow<T, f64>>,
    selectable: Option<PerRow<T, bool>>,
    row_view: Option<PerRow<T, Option<Retained<NSTableRowView>>>>,
    added: Option<Added<T>>,
    drag: Option<Drag<T>>,
}

impl<T: 'static> TableRows<T> {
    /// `count` rows, the cell of each in a column from `cell`.
    pub fn new(
        count: impl Fn(&T, &NSTableView) -> usize + 'static,
        cell: impl Fn(&T, &NSTableView, Option<&NSTableColumn>, usize) -> Option<Retained<NSView>> + 'static,
    ) -> Self {
        TableRows {
            count: Box::new(count),
            cell: Box::new(cell),
            selection: None,
            sorted: None,
            group: None,
            height: None,
            selectable: None,
            row_view: None,
            added: None,
            drag: None,
        }
    }

    /// Runs `changed` when the table's selection changed.
    #[must_use]
    pub fn on_selection(mut self, changed: impl Fn(&T) + 'static) -> Self {
        self.selection = Some(Box::new(changed));
        self
    }

    /// Runs `sorted` when the user changed the table's sort descriptors.
    #[must_use]
    pub fn on_sort(mut self, sorted: impl Fn(&T, &NSTableView) + 'static) -> Self {
        self.sorted = Some(Box::new(sorted));
        self
    }

    /// Makes the rows for which `group` holds group rows.
    #[must_use]
    pub fn group_rows(mut self, group: impl Fn(&T, &NSTableView, usize) -> bool + 'static) -> Self {
        self.group = Some(Box::new(group));
        self
    }

    /// Gives each row the height `height` says in place of the table's row height.
    #[must_use]
    pub fn heights(mut self, height: impl Fn(&T, &NSTableView, usize) -> f64 + 'static) -> Self {
        self.height = Some(Box::new(height));
        self
    }

    /// Lets the user select only the rows for which `selectable` holds.
    #[must_use]
    pub fn selectable(mut self, selectable: impl Fn(&T, &NSTableView, usize) -> bool + 'static) -> Self {
        self.selectable = Some(Box::new(selectable));
        self
    }

    /// Shows each row in the row view `row_view` makes, or AppKit's own where it makes none.
    #[must_use]
    pub fn row_views(
        mut self,
        row_view: impl Fn(&T, &NSTableView, usize) -> Option<Retained<NSTableRowView>> + 'static,
    ) -> Self {
        self.row_view = Some(Box::new(row_view));
        self
    }

    /// Runs `added` on each row view the table adds, with its row.
    #[must_use]
    pub fn on_row_added(mut self, added: impl Fn(&T, &NSTableRowView, usize) + 'static) -> Self {
        self.added = Some(Box::new(added));
        self
    }

    /// Lets rows be dragged with what `writer` puts on the pasteboard, and dropped where `validate` allows, at the
    /// row AppKit proposes, as `accept` takes them.
    #[must_use]
    pub fn drag(
        mut self,
        writer: impl Fn(&T, &NSTableView, usize) -> Writer + 'static,
        validate: impl Fn(
            &T,
            &NSTableView,
            &ProtocolObject<dyn NSDraggingInfo>,
            isize,
            NSTableViewDropOperation,
        ) -> NSDragOperation
        + 'static,
        accept: impl Fn(&T, &NSTableView, &ProtocolObject<dyn NSDraggingInfo>, isize) -> bool + 'static,
    ) -> Self {
        self.drag = Some((Box::new(writer), Box::new(validate), Box::new(accept)));
        self
    }

    /// The optional callbacks that were left out.
    fn absent(&self) -> Vec<Sel> {
        let drag = self.drag.is_some();
        [
            (sel!(tableViewSelectionDidChange:), self.selection.is_some()),
            (sel!(tableView:sortDescriptorsDidChange:), self.sorted.is_some()),
            (sel!(tableView:isGroupRow:), self.group.is_some()),
            (sel!(tableView:heightOfRow:), self.height.is_some()),
            (sel!(tableView:shouldSelectRow:), self.selectable.is_some()),
            (sel!(tableView:rowViewForRow:), self.row_view.is_some()),
            (sel!(tableView:didAddRowView:forRow:), self.added.is_some()),
            (sel!(tableView:pasteboardWriterForRow:), drag),
            (sel!(tableView:validateDrop:proposedRow:proposedDropOperation:), drag),
            (sel!(tableView:acceptDrop:row:dropOperation:), drag),
        ]
        .into_iter()
        .filter_map(|(selector, given)| (!given).then_some(selector))
        .collect()
    }
}

/// [`TableRows`] of an owner of any class.
pub trait Rows {
    fn count(&self, table: &NSTableView) -> usize;
    fn cell(&self, table: &NSTableView, column: Option<&NSTableColumn>, row: usize) -> Option<Retained<NSView>>;
    fn selection_changed(&self);
    fn sorted(&self, table: &NSTableView);
    fn is_group(&self, table: &NSTableView, row: usize) -> bool;
    fn height(&self, table: &NSTableView, row: usize) -> f64;
    fn selectable(&self, table: &NSTableView, row: usize) -> bool;
    fn row_view(&self, table: &NSTableView, row: usize) -> Option<Retained<NSTableRowView>>;
    fn added(&self, view: &NSTableRowView, row: usize);
    fn writer(&self, table: &NSTableView, row: usize) -> Writer;
    fn validate(
        &self,
        table: &NSTableView,
        info: &ProtocolObject<dyn NSDraggingInfo>,
        row: isize,
        operation: NSTableViewDropOperation,
    ) -> NSDragOperation;
    fn accept(&self, table: &NSTableView, info: &ProtocolObject<dyn NSDraggingInfo>, row: isize) -> bool;
    fn owner(&self) -> Option<Retained<AnyObject>>;
}

struct Bound<T: ClassType> {
    owner: Weak<T>,
    rows: TableRows<T>,
}

impl<T: ClassType + 'static> Rows for Bound<T> {
    fn count(&self, table: &NSTableView) -> usize {
        self.owner.load().map_or(0, |owner| (self.rows.count)(&owner, table))
    }

    fn cell(&self, table: &NSTableView, column: Option<&NSTableColumn>, row: usize) -> Option<Retained<NSView>> {
        (self.rows.cell)(&*self.owner.load()?, table, column, row)
    }

    fn selection_changed(&self) {
        if let (Some(owner), Some(changed)) = (self.owner.load(), &self.rows.selection) {
            changed(&owner);
        }
    }

    fn sorted(&self, table: &NSTableView) {
        if let (Some(owner), Some(sorted)) = (self.owner.load(), &self.rows.sorted) {
            sorted(&owner, table);
        }
    }

    fn is_group(&self, table: &NSTableView, row: usize) -> bool {
        let group = self.rows.group.as_ref();
        self.owner
            .load()
            .zip(group)
            .is_some_and(|(owner, group)| group(&owner, table, row))
    }

    fn height(&self, table: &NSTableView, row: usize) -> f64 {
        let height = self.rows.height.as_ref();
        self.owner
            .load()
            .zip(height)
            .map_or_else(|| table.rowHeight(), |(owner, height)| height(&owner, table, row))
    }

    fn selectable(&self, table: &NSTableView, row: usize) -> bool {
        let selectable = self.rows.selectable.as_ref();
        self.owner
            .load()
            .zip(selectable)
            .is_none_or(|(owner, selectable)| selectable(&owner, table, row))
    }

    fn row_view(&self, table: &NSTableView, row: usize) -> Option<Retained<NSTableRowView>> {
        self.rows.row_view.as_ref()?(&*self.owner.load()?, table, row)
    }

    fn added(&self, view: &NSTableRowView, row: usize) {
        if let (Some(owner), Some(added)) = (self.owner.load(), &self.rows.added) {
            added(&owner, view, row);
        }
    }

    fn writer(&self, table: &NSTableView, row: usize) -> Writer {
        self.rows.drag.as_ref()?.0(&*self.owner.load()?, table, row)
    }

    fn validate(
        &self,
        table: &NSTableView,
        info: &ProtocolObject<dyn NSDraggingInfo>,
        row: isize,
        operation: NSTableViewDropOperation,
    ) -> NSDragOperation {
        let drag = self.rows.drag.as_ref();
        self.owner
            .load()
            .zip(drag)
            .map_or(NSDragOperation::None, |(owner, drag)| {
                drag.1(&owner, table, info, row, operation)
            })
    }

    fn accept(&self, table: &NSTableView, info: &ProtocolObject<dyn NSDraggingInfo>, row: isize) -> bool {
        let drag = self.rows.drag.as_ref();
        self.owner
            .load()
            .zip(drag)
            .is_some_and(|(owner, drag)| drag.2(&owner, table, info, row))
    }

    fn owner(&self) -> Option<Retained<AnyObject>> {
        self.owner.load().map(super::any)
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `TableSource` does not implement Drop.
    /// The data source and delegate of one table view, answering from the [`TableRows`] of its owner.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDETableSource"]
    #[ivars = (Box<dyn Rows>, Vec<Sel>)]
    pub struct TableSource;

    unsafe impl NSObjectProtocol for TableSource {}

    unsafe impl NSControlTextEditingDelegate for TableSource {}

    unsafe impl NSTableViewDataSource for TableSource {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn row_count(&self, table: &NSTableView) -> isize {
            guarded(0, || isize::try_from(self.rows().count(table)).unwrap_or(0))
        }

        #[unsafe(method(tableView:sortDescriptorsDidChange:))]
        fn sort_changed(&self, table: &NSTableView, _old: &NSArray<NSSortDescriptor>) {
            guarded((), || self.rows().sorted(table));
        }

        #[unsafe(method_id(tableView:pasteboardWriterForRow:))]
        fn writer(&self, table: &NSTableView, row: isize) -> Writer {
            guarded(None, || self.rows().writer(table, usize::try_from(row).ok()?))
        }

        #[unsafe(method(tableView:validateDrop:proposedRow:proposedDropOperation:))]
        fn validate_drop(
            &self,
            table: &NSTableView,
            info: &ProtocolObject<dyn NSDraggingInfo>,
            row: isize,
            operation: NSTableViewDropOperation,
        ) -> NSDragOperation {
            guarded(NSDragOperation::None, || self.rows().validate(table, info, row, operation))
        }

        #[unsafe(method(tableView:acceptDrop:row:dropOperation:))]
        fn accept_drop(
            &self,
            table: &NSTableView,
            info: &ProtocolObject<dyn NSDraggingInfo>,
            row: isize,
            _operation: NSTableViewDropOperation,
        ) -> bool {
            guarded(false, || self.rows().accept(table, info, row))
        }
    }

    unsafe impl NSTableViewDelegate for TableSource {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for(&self, table: &NSTableView, column: Option<&NSTableColumn>, row: isize) -> Option<Retained<NSView>> {
            guarded(None, || self.rows().cell(table, column, usize::try_from(row).ok()?))
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _notification: &NSNotification) {
            guarded((), || self.rows().selection_changed());
        }

        #[unsafe(method(tableView:isGroupRow:))]
        fn is_group_row(&self, table: &NSTableView, row: isize) -> bool {
            guarded(false, || usize::try_from(row).is_ok_and(|row| self.rows().is_group(table, row)))
        }

        #[unsafe(method(tableView:heightOfRow:))]
        fn height_of_row(&self, table: &NSTableView, row: isize) -> f64 {
            guarded(table.rowHeight(), || match usize::try_from(row) {
                Ok(row) => self.rows().height(table, row),
                Err(_) => table.rowHeight(),
            })
        }

        #[unsafe(method(tableView:shouldSelectRow:))]
        fn should_select_row(&self, table: &NSTableView, row: isize) -> bool {
            guarded(true, || usize::try_from(row).is_ok_and(|row| self.rows().selectable(table, row)))
        }

        #[unsafe(method_id(tableView:rowViewForRow:))]
        fn row_view(&self, table: &NSTableView, row: isize) -> Option<Retained<NSTableRowView>> {
            guarded(None, || self.rows().row_view(table, usize::try_from(row).ok()?))
        }

        #[unsafe(method(tableView:didAddRowView:forRow:))]
        fn did_add_row_view(&self, _table: &NSTableView, view: &NSTableRowView, row: isize) {
            guarded((), || {
                if let Ok(row) = usize::try_from(row) {
                    self.rows().added(view, row);
                }
            });
        }
    }

    impl TableSource {
        #[unsafe(method(respondsToSelector:))]
        fn responds_to(&self, selector: Sel) -> bool {
            // SAFETY: NSObject's implementation, with this method's signature.
            !self.ivars().1.contains(&selector) && unsafe { msg_send![super(self), respondsToSelector: selector] }
        }
    }
);

impl TableSource {
    /// Makes a source of `rows` of `owner` the data source and delegate of `table`, which keeps it while it lives.
    pub fn attach<T: ClassType + 'static>(table: &NSTableView, owner: &T, rows: TableRows<T>) {
        let absent = rows.absent();
        let bound: Box<dyn Rows> = Box::new(Bound {
            owner: Weak::new(owner),
            rows,
        });
        let this = TableSource::alloc(table.mtm()).set_ivars((bound, absent));
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let this: Retained<TableSource> = unsafe { msg_send![super(this), init] };
        super::keep(table, &*this);
        // SAFETY: The source implements both protocols; the table holds them weakly, and keeps the source itself.
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(&*this)));
            table.setDelegate(Some(ProtocolObject::from_ref(&*this)));
        }
    }

    /// The owner whose rows `table` shows through a [`TableSource`], if it is an `O` and still lives.
    pub fn owner<O: DowncastTarget>(table: &NSTableView) -> Option<Retained<O>> {
        // SAFETY: Asking for the data source only reads; the table keeps a source it was attached to.
        let source: Retained<AnyObject> = unsafe { table.dataSource() }?.into();
        super::owner_as(source.downcast::<TableSource>().ok()?.rows().owner())
    }

    fn rows(&self) -> &dyn Rows {
        &*self.ivars().0
    }
}
