//! The table of a timeline: its keys, the links in its cards and the turns its width changes at.

use std::cell::OnceCell;
use std::rc::{Rc, Weak};

use dispatch2::MainThreadBound;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSColor, NSEvent, NSTableColumn, NSTableColumnResizingOptions, NSTableView,
    NSTableViewColumnAutoresizingStyle, NSTableViewSelectionHighlightStyle, NSTableViewStyle, NSView,
};
use objc2_foundation::{NSObjectProtocol, NSSize, NSString};
use splat_i18n::t;

use super::Timeline;
use ide_ui_common::source::TableRows;
use ide_ui_common::util::{guarded, main_soon, ns};

/// The tab a timeline belongs to, as the timeline reaches it.
pub(crate) trait TimelineOwner {
    fn timeline(&self) -> &Timeline;
    /// Whether the tab is still among the open ones.
    fn is_open(&self) -> bool;
    /// The user pressed the key that stops the turn.
    fn stop(&self);
    /// Opens the file or folder a clicked link of an answer names; `false` for an address AppKit opens.
    fn open_link(&self, address: &str) -> bool;
    /// Some of the timeline shows on a screen again.
    fn came_into_view(&self);
}

pub(crate) struct TableIvars {
    owner: OnceCell<Weak<dyn TimelineOwner>>,
}

define_class!(
    // SAFETY: NSTableView has no subclassing requirements and `TimelineTable` does not implement Drop.
    #[unsafe(super(NSTableView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentTimelineTable"]
    #[ivars = TableIvars]
    pub(crate) struct TimelineTable;

    unsafe impl NSObjectProtocol for TimelineTable {}

    impl TimelineTable {
        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            if !self.inLiveResize() {
                guarded((), || main_soon(self.later(|owner| owner.timeline().width_changed())));
            }
        }

        #[unsafe(method(viewDidEndLiveResize))]
        fn did_end_live_resize(&self) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), viewDidEndLiveResize] };
            guarded((), || {
                if let Some(owner) = self.owner() {
                    owner.timeline().width_changed();
                }
            });
        }

        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(owner) = self.owner()
                    && crate::stop::stop_key_pressed(self.mtm())
                {
                    owner.stop();
                }
            });
        }

        // The plan in the selected row comes next for Tab: its text is selectable, so the keyboard marks passages
        // of it to comment on; the views in a table's rows are not in the window's key view loop.
        #[unsafe(method_id(nextValidKeyView))]
        fn next_valid_key_view(&self) -> Option<Retained<NSView>> {
            let plan = guarded(None, || {
                let owner = self.owner()?;
                let text = owner.timeline().plan_text_of_row(self.selectedRow())?;
                let view: Retained<NSView> = Retained::into_super(Retained::into_super(text));
                (view.window().is_some() && !view.isHiddenOrHasHiddenAncestor()).then_some(view)
            });
            plan.or_else(|| self.following_key_view())
        }

        /// The view Tab goes to after the timeline and the plan in it, for the text of a card in it.
        #[unsafe(method_id(ideAgentFollowingKeyView))]
        fn following_key_view_of_card(&self) -> Option<Retained<NSView>> {
            guarded(None, || self.following_key_view())
        }

        /// Opens the file or folder a clicked link in the text of a card names; `NO` for an address AppKit opens.
        #[unsafe(method(ideAgentOpenLink:))]
        fn open_link_of_card(&self, address: &NSString) -> Bool {
            guarded(Bool::NO, || Bool::new(self.open_link(&address.to_string())))
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let handled = guarded(false, || {
                let characters = event.charactersIgnoringModifiers().map(|s| s.to_string()).unwrap_or_default();
                if characters != " " && characters != "\r" {
                    return false;
                }
                let row = self.selectedRow();
                let owner = self.owner();
                owner.is_some_and(|owner| owner.timeline().toggle_row(row))
            });
            if !handled {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }
    }
);

impl TimelineTable {
    /// The table of a timeline, which has rows once it knows its owner.
    pub(super) fn new(mtm: MainThreadMarker) -> Retained<TimelineTable> {
        let frame = ide_ui_common::style::START_FRAME;
        let this = TimelineTable::alloc(mtm).set_ivars(TableIvars { owner: OnceCell::new() });
        // SAFETY: NSTableView's initializer, called once on the newly allocated object.
        let table: Retained<TimelineTable> = unsafe { msg_send![super(this), initWithFrame: frame] };
        let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns("entry"));
        column.setResizingMask(NSTableColumnResizingOptions::AutoresizingMask);
        table.addTableColumn(&column);
        table.setHeaderView(None);
        table.setStyle(NSTableViewStyle::Plain);
        table.setIntercellSpacing(NSSize::new(0.0, 0.0));
        table.setBackgroundColor(&NSColor::clearColor());
        table.setSelectionHighlightStyle(NSTableViewSelectionHighlightStyle::Regular);
        table.setAllowsEmptySelection(true);
        table.setRowHeight(40.0);
        table.setUsesAutomaticRowHeights(false);
        table.setColumnAutoresizingStyle(NSTableViewColumnAutoresizingStyle::FirstColumnOnlyAutoresizingStyle);
        table.setAccessibilityLabel(Some(&ns(t("Verlauf der Sitzung"))));
        ide_ui_common::source::TableSource::attach(&table, &*table, rows());
        table
    }

    /// The view Tab goes to after the timeline and the plan in it.
    pub(crate) fn following_key_view(&self) -> Option<Retained<NSView>> {
        // SAFETY: The superclass's implementation, which takes nothing and returns a view or nil.
        unsafe { msg_send![super(self), nextValidKeyView] }
    }

    /// The tab the table shows the timeline of, while it is open.
    fn owner(&self) -> Option<Rc<dyn TimelineOwner>> {
        self.ivars().owner.get()?.upgrade().filter(|owner| owner.is_open())
    }

    /// Hands the table its tab, once the tab is made; the first one stays.
    pub(crate) fn set_owner(&self, owner: Weak<dyn TimelineOwner>) {
        self.ivars().owner.get_or_init(|| owner);
    }

    /// `then` with the tab of the table, for when it runs on the main thread later and the tab is still open.
    pub(super) fn later(
        &self,
        then: impl FnOnce(Rc<dyn TimelineOwner>) + Send + 'static,
    ) -> impl FnOnce() + Send + 'static {
        let table = MainThreadBound::new(objc2::rc::Weak::from(self), self.mtm());
        move || {
            let table = MainThreadMarker::new().and_then(|mtm| table.get(mtm).load());
            if let Some(owner) = table.and_then(|table| table.owner()) {
                then(owner);
            }
        }
    }

    /// Opens the file or folder a clicked link of an answer names; `false` for an address AppKit opens.
    pub(crate) fn open_link(&self, address: &str) -> bool {
        let owner = self.ivars().owner.get().and_then(Weak::upgrade);
        owner.is_some_and(|owner| owner.open_link(address))
    }
}

/// The rows of the timeline, each with its own height and row view.
fn rows() -> TableRows<TimelineTable> {
    TableRows::new(
        |table: &TimelineTable, _| table.owner().map_or(0, |owner| owner.timeline().table_rows()),
        |table, _, _, row| table.owner()?.timeline().cell(row),
    )
    .heights(|table, _, row| table.owner().map_or(20.0, |owner| owner.timeline().row_height(row)))
    .row_views(|table, _, row| Some(table.owner()?.timeline().row_view(row)))
}
