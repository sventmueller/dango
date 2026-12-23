//! The table of a timeline: its keys, the links in its cards and the turns its width changes at.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSColor, NSEvent, NSTableColumn, NSTableColumnResizingOptions, NSTableView,
    NSTableViewColumnAutoresizingStyle, NSTableViewSelectionHighlightStyle, NSTableViewStyle, NSView,
};
use objc2_foundation::{NSObjectProtocol, NSSize, NSString};
use splat_i18n::t;

use crate::AgentKey;
use crate::tab::AgentTab;
use crate::target::AgentTarget;
use ide_ui_common::util::{guarded, main_soon, ns};

pub(crate) struct TableIvars {
    key: AgentKey,
    tab: RefCell<Weak<AgentTab>>,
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
            let key = self.ivars().key;
            if !self.inLiveResize() {
                guarded((), || {
                    main_soon(move || {
                        if let Some(tab) = crate::get(key) {
                            tab.conversation().width_changed();
                        }
                    });
                });
            }
        }

        #[unsafe(method(viewDidEndLiveResize))]
        fn did_end_live_resize(&self) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), viewDidEndLiveResize] };
            guarded((), || {
                if let Some(tab) = self.tab() {
                    tab.conversation().width_changed();
                }
            });
        }

        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(tab) = self.tab()
                    && crate::stop::stop_key_pressed(self.mtm())
                {
                    tab.stop_turn(crate::Stop::Key);
                }
            });
        }

        // The plan in the selected row comes next for Tab: its text is selectable, so the keyboard marks passages
        // of it to comment on; the views in a table's rows are not in the window's key view loop.
        #[unsafe(method_id(nextValidKeyView))]
        fn next_valid_key_view(&self) -> Option<Retained<NSView>> {
            let plan = guarded(None, || {
                let tab = self.tab()?;
                let text = tab.conversation().plan_text_of_row(self.selectedRow())?;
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
                let tab = self.tab();
                tab.is_some_and(|tab| tab.conversation().toggle_row(row))
            });
            if !handled {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }
    }
);

impl TimelineTable {
    /// The table of the tab `key`, whose rows `target` answers for.
    pub(super) fn new(mtm: MainThreadMarker, key: AgentKey, target: &AgentTarget) -> Retained<TimelineTable> {
        let frame = ide_ui_common::style::START_FRAME;
        let this = TimelineTable::alloc(mtm).set_ivars(TableIvars {
            key,
            tab: RefCell::new(Weak::new()),
        });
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
        ide_ui_common::source::TableSource::attach(&table, target, AgentTarget::timeline_rows());
        table
    }

    /// The view Tab goes to after the timeline and the plan in it.
    pub(crate) fn following_key_view(&self) -> Option<Retained<NSView>> {
        // SAFETY: The superclass's implementation, which takes nothing and returns a view or nil.
        unsafe { msg_send![super(self), nextValidKeyView] }
    }

    /// The open tab the table shows the timeline of.
    fn tab(&self) -> Option<Rc<AgentTab>> {
        let tab = self.ivars().tab.borrow().upgrade()?;
        tab.agents()?.tab(self.ivars().key)
    }

    /// Hands the table its tab, once the tab is made.
    pub(crate) fn set_tab(&self, tab: Weak<AgentTab>) {
        *self.ivars().tab.borrow_mut() = tab;
    }

    /// Opens the file or folder a clicked link of an answer names; `false` for an address AppKit opens.
    pub(crate) fn open_link(&self, address: &str) -> bool {
        let tab = self.ivars().tab.borrow().upgrade();
        tab.is_some_and(|tab| crate::card_links::open_link(&tab, address))
    }
}
