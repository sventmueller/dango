//! Finding files, commands, symbols and text in the window's folder.

use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, sel};
use objc2_app_kit::NSMenuItem;

use super::{Commands, Of};
use crate::window::{WindowController, validate};

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `FindingCommands` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEFindingCommands"]
    #[ivars = Of]
    pub(super) struct FindingCommands;

    impl FindingCommands {
        #[unsafe(method(ideQuickOpen:))]
        fn quick_open(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| window.folder().show_quick_open(""));
        }

        #[unsafe(method(ideCommandPalette:))]
        fn command_palette(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| {
                if let Some(tab) = window.tabs().current() {
                    crate::palette::open(window.context().terminals().views(), &tab.window(), tab.content());
                }
            });
        }

        #[unsafe(method(ideProjectSymbols:))]
        fn project_symbols(&self, _sender: Option<&AnyObject>) {
            self.ivars().act_when_ready(|window| {
                if validate::offers_symbols(window) {
                    window.folder().show_quick_open("#");
                }
            });
        }

        #[unsafe(method(ideSearchProject:))]
        fn search_project(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| window.folder().show_search());
        }
    }
);

impl Commands for FindingCommands {
    fn works(window: &WindowController, action: Sel, _item: &NSMenuItem) -> bool {
        if action == sel!(ideQuickOpen:) || action == sel!(ideSearchProject:) {
            return window.folder().has_workspace() || window.folder().is_loading();
        }
        action != sel!(ideProjectSymbols:) || window.folder().is_loading() || validate::offers_symbols(window)
    }
}
