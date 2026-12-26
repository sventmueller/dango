//! Opening browser tabs and the commands of the browser tab in front.

use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, sel};
use objc2_app_kit::NSMenuItem;

use super::{Commands, Of};
use crate::window::WindowController;

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `BrowserCommands` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEBrowserCommands"]
    #[ivars = Of]
    pub(super) struct BrowserCommands;

    impl BrowserCommands {
        #[unsafe(method(ideNewBrowser:))]
        fn new_browser(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| {
                window.tabs().at_end(|| {
                    let _ = ide_ui_browser::open_tab(window.context().browser(), window.mtm(), window.handle().id(), None);
                });
            });
        }

        #[unsafe(method(ideBrowserFocusAddress:))]
        fn focus_address(&self, _sender: Option<&AnyObject>) {
            self.perform(sel!(ideBrowserFocusAddress:));
        }

        #[unsafe(method(ideBrowserReload:))]
        fn reload(&self, _sender: Option<&AnyObject>) {
            self.perform(sel!(ideBrowserReload:));
        }

        #[unsafe(method(ideBrowserBack:))]
        fn back(&self, _sender: Option<&AnyObject>) {
            self.perform(sel!(ideBrowserBack:));
        }

        #[unsafe(method(ideBrowserForward:))]
        fn forward(&self, _sender: Option<&AnyObject>) {
            self.perform(sel!(ideBrowserForward:));
        }
    }
);

impl BrowserCommands {
    fn perform(&self, action: Sel) {
        self.ivars()
            .act(|window| ide_ui_browser::perform(window.context().browser(), window.handle().id(), action));
    }
}

impl Commands for BrowserCommands {
    fn works(window: &WindowController, action: Sel, _item: &NSMenuItem) -> bool {
        action == sel!(ideNewBrowser:)
            || ide_ui_browser::validate(window.context().browser(), window.handle().id(), action)
    }
}
