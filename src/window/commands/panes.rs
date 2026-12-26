//! Splitting a tab into panes and moving between them.

use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class};
use objc2_app_kit::{NSMenuItem, NSView};

use super::{Commands, Of, tag_of};
use crate::window::{WindowController, documents, panes};

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `PaneCommands` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEPaneCommands"]
    #[ivars = Of]
    pub(super) struct PaneCommands;

    impl PaneCommands {
        #[unsafe(method(ideFocusNextPanel:))]
        fn focus_next(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| {
                if let Some(tab) = window.tabs().current() {
                    tab.focus_next_pane();
                }
            });
        }

        #[unsafe(method(ideSplitRight:))]
        fn split_right(&self, _sender: Option<&AnyObject>) {
            self.ivars()
                .act(|window| window.panes().split_active(documents::side_with_option()));
        }

        #[unsafe(method(ideSplitBelow:))]
        fn split_below(&self, _sender: Option<&AnyObject>) {
            self.ivars()
                .act(|window| window.panes().split_active(panes::Side::Below));
        }

        #[unsafe(method(ideClosePane:))]
        fn close(&self, sender: Option<&AnyObject>) {
            self.ivars()
                .act(|window| window.panes().close_by_tag(sender.map(|_| tag_of(sender))));
        }

        #[unsafe(method(ideNewTabInPane:))]
        fn new_tab(&self, sender: Option<&AnyObject>) {
            let button = sender.and_then(|sender| sender.downcast_ref::<NSView>());
            self.ivars()
                .act(|window| window.panes().new_tab_in_pane(tag_of(sender), button));
        }

        #[unsafe(method(ideZoomPane:))]
        fn zoom(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| window.panes().toggle_zoom());
        }

        #[unsafe(method(ideNextPaneTab:))]
        fn next_tab(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| window.panes().select_tab_relative(1));
        }

        #[unsafe(method(idePreviousPaneTab:))]
        fn previous_tab(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| window.panes().select_tab_relative(-1));
        }
    }
);

impl Commands for PaneCommands {
    fn works(window: &WindowController, action: Sel, _item: &NSMenuItem) -> bool {
        window.panes().room().allows(action).unwrap_or(true)
    }
}
