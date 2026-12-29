//! Opening, closing and changing between the window's tabs.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, sel};
use objc2_app_kit::{NSApplication, NSMenuItem, NSWindow};

use super::{Commands, Of, tag_of};
use crate::window::{TabId, WindowController, closable_key_window, new_tab_button};

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `TabCommands` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDETabCommands"]
    #[ivars = Of]
    pub(super) struct TabCommands;

    impl TabCommands {
        #[unsafe(method(ideNewTab:))]
        fn new_tab(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(new_tab_button::open);
        }

        #[unsafe(method(ideNewFile:))]
        fn new_file(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| {
                let size = ide_core::settings::Settings::load_user().get(&ide_core::settings::keys::FONT_SIZE);
                window.tabs().at_end(|| crate::editor::new_untitled(window.context().editor(), window, size));
            });
        }

        #[unsafe(method(ideMergeAllWindows:))]
        fn merge_all_windows(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| window.tabs().merge());
        }

        #[unsafe(method(ideCloseTab:))]
        fn close_tab(&self, _sender: Option<&AnyObject>) {
            self.ivars()
                .act(|window| close_tab_or_front(window, closable_key_window(self.mtm())));
        }

        #[unsafe(method(ideCloseTabButton:))]
        fn close_tab_by_button(&self, sender: Option<&AnyObject>) {
            self.ivars().act(|window| {
                if let Some(tab) = TabId::from_tag(tag_of(sender)) {
                    window.tabs().close(tab);
                }
            });
        }

        #[unsafe(method(ideCloseWindow:))]
        fn close_window(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| {
                // The command reaches the folder's window also while a panel, such as the ACP registry, is the key
                // window, which it closes then.
                match NSApplication::sharedApplication(self.mtm()).keyWindow() {
                    Some(key) if !window.tabs().owns(&key) => key.performClose(None),
                    _ => window.close_window(),
                }
            });
        }

        #[unsafe(method(ideReopenClosedTab:))]
        fn reopen_closed_tab(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| window.tabs().reopen_closed());
        }

        #[unsafe(method(ideNextTab:))]
        fn next_tab(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| window.tabs().select_relative(true));
        }

        #[unsafe(method(idePreviousTab:))]
        fn previous_tab(&self, _sender: Option<&AnyObject>) {
            self.ivars().act(|window| window.tabs().select_relative(false));
        }
    }
);

impl Commands for TabCommands {
    fn works(window: &WindowController, action: Sel, _item: &NSMenuItem) -> bool {
        if action == sel!(ideMergeAllWindows:) {
            return !window.tabs().apart().is_empty();
        }
        if action == sel!(ideReopenClosedTab:) {
            return window.tabs().has_closed();
        }
        if action == sel!(ideCloseTab:) {
            let front = closable_key_window(window.mtm());
            let is_ours = front.is_none_or(|front| window.tabs().owns(&front));
            let selected = window.tabs().selected();
            return !(is_ours && selected.is_some_and(|id| window.workspace().holds_fixed(id)));
        }
        if action == sel!(ideNextTab:) || action == sel!(idePreviousTab:) {
            let tabbed = window.window().and_then(|window| window.tabbedWindows());
            return tabbed.is_some_and(|tabbed| tabbed.count() > 1);
        }
        true
    }
}

/// Closes `front`, the window in front that "Tab schließen" reached `controller` from, unless it shows one of its
/// tabs; else the selected tab or the active pane.
pub(crate) fn close_tab_or_front(controller: &WindowController, front: Option<Retained<NSWindow>>) {
    match front.filter(|front| !controller.tabs().owns(front)) {
        Some(front) => front.performClose(None),
        None => match controller.tabs().selected() {
            Some(id) => controller.tabs().close(id),
            None => controller.panes().close_active(),
        },
    }
}
