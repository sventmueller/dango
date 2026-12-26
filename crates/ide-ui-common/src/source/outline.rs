//! The data source and delegate of an outline view, from the children of each item and a cell per item.

use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject, Sel};
use objc2::{ClassType, DefinedClass, DowncastTarget, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControlTextEditingDelegate, NSOutlineView, NSOutlineViewDataSource, NSOutlineViewDelegate, NSTableColumn,
    NSTableRowView, NSView,
};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSString};

use crate::util::guarded;

type PerItem<T, R> = Box<dyn Fn(&T, &NSOutlineView, &AnyObject) -> R>;
type Count<T> = Box<dyn Fn(&T, &NSOutlineView, Option<&AnyObject>) -> usize>;
type Selection<T> = Box<dyn Fn(&T)>;
type Expansion<T> = Box<dyn Fn(&T, &NSNotification, bool)>;
type Child<T> = Box<dyn Fn(&T, &NSOutlineView, Option<&AnyObject>, usize) -> Option<Retained<AnyObject>>>;

/// What an outline view shows of its owner `T`: the children of each item, the top level's of none, whether an item
/// opens, and each item's cell, and what else the owner answers.
pub struct OutlineRows<T> {
    count: Count<T>,
    child: Child<T>,
    expandable: PerItem<T, bool>,
    cell: PerItem<T, Option<Retained<NSView>>>,
    height: Option<PerItem<T, f64>>,
    selectable: Option<PerItem<T, bool>>,
    row_view: Option<PerItem<T, Option<Retained<NSTableRowView>>>>,
    selection: Option<Selection<T>>,
    expansion: Option<Expansion<T>>,
}

impl<T: 'static> OutlineRows<T> {
    /// `count` children of an item, or of the top level for none, the one at an index from `child`; the items for
    /// which `expandable` holds open, and each shows the cell from `cell`.
    pub fn new(
        count: impl Fn(&T, &NSOutlineView, Option<&AnyObject>) -> usize + 'static,
        child: impl Fn(&T, &NSOutlineView, Option<&AnyObject>, usize) -> Option<Retained<AnyObject>> + 'static,
        expandable: impl Fn(&T, &NSOutlineView, &AnyObject) -> bool + 'static,
        cell: impl Fn(&T, &NSOutlineView, &AnyObject) -> Option<Retained<NSView>> + 'static,
    ) -> Self {
        OutlineRows {
            count: Box::new(count),
            child: Box::new(child),
            expandable: Box::new(expandable),
            cell: Box::new(cell),
            height: None,
            selectable: None,
            row_view: None,
            selection: None,
            expansion: None,
        }
    }

    /// Gives each item's row the height `height` says in place of the outline's row height.
    #[must_use]
    pub fn heights(mut self, height: impl Fn(&T, &NSOutlineView, &AnyObject) -> f64 + 'static) -> Self {
        self.height = Some(Box::new(height));
        self
    }

    /// Lets the user select only the items for which `selectable` holds.
    #[must_use]
    pub fn selectable(mut self, selectable: impl Fn(&T, &NSOutlineView, &AnyObject) -> bool + 'static) -> Self {
        self.selectable = Some(Box::new(selectable));
        self
    }

    /// Shows each item in the row view `row_view` makes, or AppKit's own where it makes none, in place of the panels'.
    #[must_use]
    pub fn row_views(
        mut self,
        row_view: impl Fn(&T, &NSOutlineView, &AnyObject) -> Option<Retained<NSTableRowView>> + 'static,
    ) -> Self {
        self.row_view = Some(Box::new(row_view));
        self
    }

    /// Runs `changed` when the outline's selection changed.
    #[must_use]
    pub fn on_selection(mut self, changed: impl Fn(&T) + 'static) -> Self {
        self.selection = Some(Box::new(changed));
        self
    }

    /// Runs `changed` with AppKit's notification after an item opened, `true`, or closed, `false`.
    #[must_use]
    pub fn on_expansion(mut self, changed: impl Fn(&T, &NSNotification, bool) + 'static) -> Self {
        self.expansion = Some(Box::new(changed));
        self
    }

    /// The optional callbacks that were left out.
    fn absent(&self) -> Vec<Sel> {
        let expansion = self.expansion.is_some();
        [
            (sel!(outlineView:heightOfRowByItem:), self.height.is_some()),
            (sel!(outlineView:shouldSelectItem:), self.selectable.is_some()),
            (sel!(outlineViewSelectionDidChange:), self.selection.is_some()),
            (sel!(outlineViewItemDidExpand:), expansion),
            (sel!(outlineViewItemDidCollapse:), expansion),
        ]
        .into_iter()
        .filter_map(|(selector, given)| (!given).then_some(selector))
        .collect()
    }
}

/// [`OutlineRows`] of an owner of any class.
pub trait Rows {
    fn count(&self, view: &NSOutlineView, item: Option<&AnyObject>) -> usize;
    fn child(&self, view: &NSOutlineView, item: Option<&AnyObject>, index: usize) -> Option<Retained<AnyObject>>;
    fn expandable(&self, view: &NSOutlineView, item: &AnyObject) -> bool;
    fn cell(&self, view: &NSOutlineView, item: &AnyObject) -> Option<Retained<NSView>>;
    fn height(&self, view: &NSOutlineView, item: &AnyObject) -> f64;
    fn selectable(&self, view: &NSOutlineView, item: &AnyObject) -> bool;
    fn row_view(&self, view: &NSOutlineView, item: &AnyObject) -> Option<Retained<NSTableRowView>>;
    fn selection_changed(&self);
    fn expansion(&self, notification: &NSNotification, open: bool);
    fn owner(&self) -> Option<Retained<AnyObject>>;
}

struct Bound<T: ClassType> {
    owner: Weak<T>,
    rows: OutlineRows<T>,
}

impl<T: ClassType + 'static> Rows for Bound<T> {
    fn count(&self, view: &NSOutlineView, item: Option<&AnyObject>) -> usize {
        self.owner
            .load()
            .map_or(0, |owner| (self.rows.count)(&owner, view, item))
    }

    fn child(&self, view: &NSOutlineView, item: Option<&AnyObject>, index: usize) -> Option<Retained<AnyObject>> {
        (self.rows.child)(&*self.owner.load()?, view, item, index)
    }

    fn expandable(&self, view: &NSOutlineView, item: &AnyObject) -> bool {
        self.owner
            .load()
            .is_some_and(|owner| (self.rows.expandable)(&owner, view, item))
    }

    fn cell(&self, view: &NSOutlineView, item: &AnyObject) -> Option<Retained<NSView>> {
        (self.rows.cell)(&*self.owner.load()?, view, item)
    }

    fn height(&self, view: &NSOutlineView, item: &AnyObject) -> f64 {
        let height = self.rows.height.as_ref();
        self.owner
            .load()
            .zip(height)
            .map_or_else(|| view.rowHeight(), |(owner, height)| height(&owner, view, item))
    }

    fn selectable(&self, view: &NSOutlineView, item: &AnyObject) -> bool {
        let selectable = self.rows.selectable.as_ref();
        self.owner
            .load()
            .zip(selectable)
            .is_none_or(|(owner, selectable)| selectable(&owner, view, item))
    }

    fn row_view(&self, view: &NSOutlineView, item: &AnyObject) -> Option<Retained<NSTableRowView>> {
        match &self.rows.row_view {
            Some(row_view) => row_view(&*self.owner.load()?, view, item),
            None => Some(crate::panel_row::PanelRow::kept(view)),
        }
    }

    fn selection_changed(&self) {
        if let (Some(owner), Some(changed)) = (self.owner.load(), &self.rows.selection) {
            changed(&owner);
        }
    }

    fn expansion(&self, notification: &NSNotification, open: bool) {
        if let (Some(owner), Some(changed)) = (self.owner.load(), &self.rows.expansion) {
            changed(&owner, notification, open);
        }
    }

    fn owner(&self) -> Option<Retained<AnyObject>> {
        self.owner.load().map(super::any)
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `OutlineSource` does not implement Drop.
    /// The data source and delegate of one outline view, answering from the [`OutlineRows`] of its owner.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEOutlineSource"]
    #[ivars = (Box<dyn Rows>, Vec<Sel>)]
    pub struct OutlineSource;

    unsafe impl NSObjectProtocol for OutlineSource {}

    unsafe impl NSControlTextEditingDelegate for OutlineSource {}

    unsafe impl NSOutlineViewDataSource for OutlineSource {
        #[unsafe(method(outlineView:numberOfChildrenOfItem:))]
        fn children_count(&self, view: &NSOutlineView, item: Option<&AnyObject>) -> isize {
            guarded(0, || isize::try_from(self.rows().count(view, item)).unwrap_or(0))
        }

        #[unsafe(method_id(outlineView:child:ofItem:))]
        fn child(&self, view: &NSOutlineView, index: isize, item: Option<&AnyObject>) -> Retained<AnyObject> {
            let found = guarded(None, || self.rows().child(view, item, usize::try_from(index).ok()?));
            found.unwrap_or_else(|| NSString::new().into())
        }

        #[unsafe(method(outlineView:isItemExpandable:))]
        fn expandable(&self, view: &NSOutlineView, item: &AnyObject) -> bool {
            guarded(false, || self.rows().expandable(view, item))
        }
    }

    unsafe impl NSOutlineViewDelegate for OutlineSource {
        #[unsafe(method_id(outlineView:rowViewForItem:))]
        fn row_view_for(&self, view: &NSOutlineView, item: &AnyObject) -> Option<Retained<NSTableRowView>> {
            guarded(None, || self.rows().row_view(view, item))
        }

        #[unsafe(method_id(outlineView:viewForTableColumn:item:))]
        fn view_for(
            &self,
            view: &NSOutlineView,
            _column: Option<&NSTableColumn>,
            item: &AnyObject,
        ) -> Option<Retained<NSView>> {
            guarded(None, || self.rows().cell(view, item))
        }

        #[unsafe(method(outlineView:heightOfRowByItem:))]
        fn row_height(&self, view: &NSOutlineView, item: &AnyObject) -> f64 {
            guarded(view.rowHeight(), || self.rows().height(view, item))
        }

        #[unsafe(method(outlineView:shouldSelectItem:))]
        fn should_select(&self, view: &NSOutlineView, item: &AnyObject) -> bool {
            guarded(true, || self.rows().selectable(view, item))
        }

        #[unsafe(method(outlineViewSelectionDidChange:))]
        fn selection_changed(&self, _notification: &NSNotification) {
            guarded((), || self.rows().selection_changed());
        }

        #[unsafe(method(outlineViewItemDidCollapse:))]
        fn did_collapse(&self, notification: &NSNotification) {
            guarded((), || self.rows().expansion(notification, false));
        }

        #[unsafe(method(outlineViewItemDidExpand:))]
        fn did_expand(&self, notification: &NSNotification) {
            guarded((), || self.rows().expansion(notification, true));
        }
    }

    impl OutlineSource {
        #[unsafe(method(respondsToSelector:))]
        fn responds_to(&self, selector: Sel) -> bool {
            // SAFETY: NSObject's implementation, with this method's signature.
            !self.ivars().1.contains(&selector) && unsafe { msg_send![super(self), respondsToSelector: selector] }
        }
    }
);

impl OutlineSource {
    /// Makes a source of `rows` of `owner` the data source and delegate of `view`, which keeps it while it lives.
    pub fn attach<T: ClassType + 'static>(view: &NSOutlineView, owner: &T, rows: OutlineRows<T>) {
        let absent = rows.absent();
        let bound: Box<dyn Rows> = Box::new(Bound {
            owner: Weak::new(owner),
            rows,
        });
        let this = OutlineSource::alloc(view.mtm()).set_ivars((bound, absent));
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let this: Retained<OutlineSource> = unsafe { msg_send![super(this), init] };
        super::keep(view, &*this);
        // SAFETY: The source implements both protocols; the outline holds them weakly, and keeps the source itself.
        unsafe {
            view.setDataSource(Some(ProtocolObject::from_ref(&*this)));
            view.setDelegate(Some(ProtocolObject::from_ref(&*this)));
        }
    }

    /// The owner whose rows `view` shows through an [`OutlineSource`], if it is an `O` and still lives.
    pub fn owner<O: DowncastTarget>(view: &NSOutlineView) -> Option<Retained<O>> {
        // SAFETY: Asking for the data source only reads; the outline keeps a source it was attached to.
        let source: Retained<AnyObject> = unsafe { view.dataSource() }?.into();
        super::owner_as(source.downcast::<OutlineSource>().ok()?.rows().owner())
    }

    fn rows(&self) -> &dyn Rows {
        &*self.ivars().0
    }
}
