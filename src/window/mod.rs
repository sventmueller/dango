//! A folder's window: the activity bar and panel on the left, its documents on the right, each in a native window
//! tab of its own (E60). The controller answers AppKit here and owns its parts, each with its state and module: the
//! folder and trust in `folder`, the window tabs, their documents and panes in `documents`, the sidebar in `sidebar`,
//! the inspector in `inspector`, the toolbar in `toolbar`, and what comes back after a restart in `layout` and `frame`.
//! What concerns the whole window is on the controller: opening it in `opening`, closing it in `closing`. The menu
//! commands are in `commands`, by area.

pub(crate) mod account_menu;
mod activity_bar;
mod agent_choices;
pub(crate) mod beyond;
mod closing;
mod commands;
mod document_area;
mod documents;
mod editor_commands;
mod editors;
pub(crate) mod file_outline;
mod flow;
pub(crate) mod markdown;
mod open_project;
pub(crate) mod record;
pub(crate) mod remote;
pub(crate) mod worktree_thread;
pub(crate) use open_project::{open_project, open_project_from};
mod folder;
pub(crate) use folder::lifecycle::{Part, trust_changed};
pub(crate) use folder::{folder_name, remote_of, rescan_folder, trust_folder};
mod frame;
mod full_screen;
mod inspector;
pub(crate) mod layout;
mod new_tab_button;
mod notice;
mod opening;
pub(crate) mod panels;
pub(crate) mod panes;
mod progress_ring;
mod quick_open;
mod registry;
mod reveal;
mod search;
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
mod shell;
mod sidebar;
mod stale_press;
pub(crate) mod tab_status;
mod tabs;
mod ticks;
pub(crate) mod toolbar;
mod validate;
mod welcome;
pub(crate) mod workspaces;

use std::cell::Cell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSMenu, NSMenuDelegate, NSMenuItem, NSMenuItemValidation, NSToolbar, NSToolbarDelegate, NSToolbarItem,
    NSToolbarItemIdentifier, NSToolbarItemValidation, NSWindow, NSWindowDelegate,
};
use objc2_foundation::{NSArray, NSNotification, NSObjectProtocol};

use crate::unchecked::Unchecked;
use crate::util::guarded;
pub(crate) use agent_choices::{AgentChoicesCache, refresh as refresh_agent_choices};
pub(crate) use documents::open_palette;
pub(crate) use editors::EditorWindow;
use ide_core::main_thread::guarded_or_ask;
pub(crate) use ide_ui_common::workspace_host::TabId;
use ide_ui_common::workspace_host::WindowId;
pub(crate) use new_tab_button::NewTabMenu;
pub(crate) use quick_open::active_file;
pub(crate) use registry::{
    by_id, deliver, for_project, frontmost, frontmost_in, open_projects, records, save_layouts, show_ignored_files,
    toggle_activity_symbol, tree_listed,
};
pub(crate) use reveal::reveal_line_in;
pub(crate) use search::SearchPanel;
pub(crate) use search::{HierarchyPanels, SearchPanels};
pub(crate) use search::{buffer_edited, files_changed as files_changed_on_disk};
pub(crate) use shell::{AppContext, Back, ContextHolder, app, try_app};
pub(crate) use sidebar::symbol_hidden;
use tabs::Document;
pub(crate) use tabs::TabKind;
pub(crate) use welcome::{open as open_welcome, orders_changed as welcome_orders_changed};

pub(crate) use ide_ui_common::workbench::Panel;

pub(crate) struct Ivars {
    context: Rc<AppContext>,
    /// The window's id among the open ones, which answers from other threads carry.
    id: WindowId,
    /// When the window took the keyboard last, as `AppContext::next_use` counts; 0 before it first did.
    used: Cell<u64>,
    folder: folder::State,
    sidebar: sidebar::State,
    inspector: inspector::State,
    documents: documents::State,
    layout: layout::State,
    notice: notice::Notice,
    closing: ide_window_model::closing::Closing,
    ticks: ticks::Ticks,
    workspace: workspaces::State,
    welcome: welcome::State,
    /// The target of the menu of the toolbar's Claude account.
    accounts: Retained<account_menu::AccountMenu>,
    commands: commands::Targets,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `WindowController` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEWindowController"]
    #[ivars = Ivars]
    pub(crate) struct WindowController;

    unsafe impl NSObjectProtocol for WindowController {}

    unsafe impl NSWindowDelegate for WindowController {
        #[unsafe(method(windowDidUpdate:))]
        fn did_update(&self, _notification: &NSNotification) {
            guarded((), || {
                if let Some(tab) = self.tabs().current() {
                    tab.follow_focus();
                }
            });
        }

        #[unsafe(method(windowDidBecomeKey:))]
        fn did_become_key(&self, notification: &NSNotification) {
            guarded((), || {
                self.ivars().used.set(self.context().next_use());
                if let Some(tab) = self.tabs().of_notification(notification) {
                    self.tabs().make_current(&tab);
                    tab.clear_above_sidebar(true);
                    self.sidebar().follow_toolbar();
                }
                documents::documents_came_forward(self);
                crate::window::remote::sync(self, ide_ui_remote::Trigger::Focus);
            });
        }

        #[unsafe(method_id(windowWillReturnUndoManager:))]
        fn will_return_undo_manager(&self, window: &NSWindow) -> Option<Retained<objc2_foundation::NSUndoManager>> {
            guarded(None, || self.tabs().of_window(window).map(|tab| tab.undo_manager()))
        }

        #[unsafe(method(windowDidChangeOcclusionState:))]
        fn did_change_occlusion(&self, notification: &NSNotification) {
            guarded((), || {
                if let Some(tab) = self.tabs().of_notification(notification) {
                    self.tabs().visibility_changed(&tab);
                }
                self.tabs().came_forward();
            });
        }

        #[unsafe(method(windowDidEnterFullScreen:))]
        fn did_enter_full_screen(&self, notification: &NSNotification) {
            guarded((), || {
                if let Some(tab) = self.tabs().of_notification(notification) {
                    tab.clear_above_sidebar(true);
                }
                self.sidebar().follow_toolbar();
            });
        }

        #[unsafe(method(windowWillExitFullScreen:))]
        fn will_exit_full_screen(&self, notification: &NSNotification) {
            guarded((), || {
                if let Some(tab) = self.tabs().of_notification(notification) {
                    tab.clear_above_sidebar(false);
                }
            });
        }

        #[unsafe(method(windowDidExitFullScreen:))]
        fn did_exit_full_screen(&self, _notification: &NSNotification) {
            guarded((), || {
                self.sidebar().follow_toolbar();
            });
        }

        #[unsafe(method(windowShouldClose:))]
        fn should_close(&self, window: &NSWindow) -> bool {
            guarded_or_ask(
                false,
                || crate::unchecked::closes(self.mtm(), Unchecked::Window),
                || match self.tabs().of_window(window) {
                    Some(_) if workspaces::closes_group_instead(self, window) => false,
                    Some(tab) if self.workspace().closes_around_fixed(&tab) => false,
                    Some(tab) if self.tabs().is_last() && self.workspace().keeps() => {
                        self.workspace().close_last_tab(&tab);
                        false
                    }
                    Some(tab) => closing::tab_may_close(self, window, &tab),
                    None => true,
                },
            )
        }

        #[unsafe(method(windowWillClose:))]
        fn will_close(&self, notification: &NSNotification) {
            guarded((), || {
                if let Some(tab) = self.tabs().of_notification(notification) {
                    self.tabs().window_tab_closes(&tab);
                }
            });
        }
    }

    unsafe impl NSToolbarDelegate for WindowController {
        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn toolbar_item(
            &self,
            _toolbar: &NSToolbar,
            id: &NSToolbarItemIdentifier,
            _insert: bool,
        ) -> Option<Retained<NSToolbarItem>> {
            guarded(None, || toolbar::make(self, &id.to_string()))
        }

        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn toolbar_default(&self, _toolbar: &NSToolbar) -> Retained<NSArray<NSToolbarItemIdentifier>> {
            guarded(NSArray::new(), toolbar::default_identifiers)
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn toolbar_allowed(&self, _toolbar: &NSToolbar) -> Retained<NSArray<NSToolbarItemIdentifier>> {
            guarded(NSArray::new(), toolbar::allowed_identifiers)
        }
    }

    unsafe impl NSMenuItemValidation for WindowController {
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            guarded(true, || validate::menu_item(self, item))
        }
    }

    unsafe impl NSToolbarItemValidation for WindowController {
        #[unsafe(method(validateToolbarItem:))]
        fn validate_toolbar_item(&self, item: &NSToolbarItem) -> bool {
            guarded(true, || toolbar::validate(self, item))
        }
    }

    // The window is the delegate of its toolbars' agent menus only.
    unsafe impl NSMenuDelegate for WindowController {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            guarded((), || toolbar::agents_menu_opens(self, menu));
        }
    }

    impl WindowController {
        #[unsafe(method(respondsToSelector:))]
        fn responds_to_selector(&self, selector: Sel) -> bool {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let own: bool = unsafe { msg_send![super(self), respondsToSelector: selector] };
            own || guarded(false, || {
                commands::answers(selector)
                    || editor_commands::editor_for(self.tabs().current().as_deref(), selector).is_some()
            })
        }

        #[unsafe(method_id(forwardingTargetForSelector:))]
        fn forwarding_target(&self, selector: Sel) -> Option<Retained<AnyObject>> {
            guarded(None, || {
                commands::target(self, selector).or_else(|| {
                    editor_commands::editor_for(self.tabs().current().as_deref(), selector).map(|editor| {
                        let editor: &AnyObject = &editor;
                        editor.retain()
                    })
                })
            })
        }

        #[unsafe(method(newWindowForTab:))]
        fn new_window_for_tab(&self, _sender: Option<&AnyObject>) {
            guarded((), || new_tab_button::open(self));
        }
    }
);

impl WindowController {
    /// Runs `f` with this window's controller once the main queue gets to it, if the window is still open.
    pub(crate) fn later(&self, f: impl FnOnce(&WindowController) + Send + 'static) {
        deliver(self.id(), f);
    }

    pub(crate) fn id(&self) -> WindowId {
        self.ivars().id
    }

    /// The window as the feature crates know it: a workspace with the same number.
    pub(crate) fn handle(&self) -> ide_ui_common::workspace_host::Workspace {
        ide_ui_common::workspace_host::Workspace::new(ide_ui_common::workbench::workspace_of(self.id()))
    }

    pub(crate) fn context(&self) -> &Rc<AppContext> {
        &self.ivars().context
    }

    /// Marks an action whose input came now, which misses its tick unless its frame is committed within a refresh, and
    /// which the updates that may wait let go first.
    pub(crate) fn mark_action(&self) {
        self.context().deferred().input();
        if let Some(view) = self.window().and_then(|window| window.contentView()) {
            self.ivars().ticks.mark(&view);
        }
    }

    /// Whether the window closed, though it is still among the open ones until the main queue gets to it.
    pub(crate) fn is_closed(&self) -> bool {
        self.ivars().closing.is_closed()
    }
}

/// The key window if it is no sheet and has a close button, which the close commands close unless it shows a tab of
/// the folder's window they reach.
pub(crate) fn closable_key_window(mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
    closable(objc2_app_kit::NSApplication::sharedApplication(mtm).keyWindow()?)
}

/// `window` if it is no sheet and has a close button.
pub(crate) fn closable(window: Retained<NSWindow>) -> Option<Retained<NSWindow>> {
    let closable = window.styleMask().contains(objc2_app_kit::NSWindowStyleMask::Closable);
    (closable && !window.isSheet()).then_some(window)
}

impl WindowController {
    /// The identifier that keeps the window tabs of this window together, and those of other windows out.
    pub(in crate::window) fn tabbing_identifier(&self) -> String {
        format!("folder {:p}", self)
    }

    /// Shows `text` at the foot of the documents of the tab in front for a few seconds.
    pub(crate) fn show_notice(&self, text: &str) {
        let Some(tab) = self.tabs().current() else { return };
        self.ivars().notice.show(self.mtm(), tab.content(), text);
    }

    /// Brings the window to the front, as the workspace that shows if it is off screen.
    pub(crate) fn bring_to_front(&self) {
        if self.workspace().is_away() {
            return workspaces::show(self);
        }
        if let Some(window) = self.window() {
            window.makeKeyAndOrderFront(None);
        }
        folder::ask_waiting_trust(self);
    }

    /// The window of the tab in front, which has the sidebar; sheets and the keyboard focus go there.
    pub(crate) fn window(&self) -> Option<Retained<NSWindow>> {
        self.tabs().current().map(|tab| tab.window().clone())
    }
}

pub(crate) use ide_ui_common::panel::in_front;
