//! A folder's window: the activity bar and panel on the left, its documents on the right, each in a native window
//! tab of its own (E60). The controller answers AppKit here and owns its parts, each with its state and module: the
//! folder and trust in `folder`, the window tabs, their documents and panes in `documents`, the sidebar in `sidebar`,
//! the inspector in `inspector`, the toolbar in `toolbar`, and what comes back after a restart in `layout` and `frame`.
//! What concerns the whole window is on the controller: opening it in `opening`, closing it in `closing`.

pub(crate) mod account_menu;
mod activity_bar;
mod agent_choices;
pub(crate) mod beyond;
mod closing;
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
use beyond::{TerminalCommand, TestCommand};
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

use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControl, NSMenu, NSMenuDelegate, NSMenuItem, NSMenuItemValidation, NSToolbar, NSToolbarDelegate, NSToolbarItem,
    NSToolbarItemIdentifier, NSToolbarItemValidation, NSView, NSWindow, NSWindowDelegate,
};
use objc2_foundation::{NSArray, NSNotification, NSObjectProtocol};

use crate::util::guarded;
pub(crate) use agent_choices::{AgentChoicesCache, refresh as refresh_agent_choices};
pub(crate) use documents::open_palette;
pub(crate) use editors::EditorWindow;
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
            guarded(true, || match self.tabs().of_window(window) {
                Some(_) if workspaces::closes_group_instead(self, window) => false,
                Some(tab) if self.tabs().is_last() && self.workspace().keeps() => {
                    self.workspace().close_last_tab(&tab);
                    false
                }
                Some(tab) => closing::tab_may_close(self, window, &tab),
                None => true,
            })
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
            own || guarded(false, || editor_commands::editor_for(self.tabs().current().as_deref(), selector).is_some())
        }

        #[unsafe(method_id(forwardingTargetForSelector:))]
        fn forwarding_target(&self, selector: Sel) -> Option<Retained<AnyObject>> {
            guarded(None, || {
                editor_commands::editor_for(self.tabs().current().as_deref(), selector).map(|editor| {
                    let editor: &AnyObject = &editor;
                    editor.retain()
                })
            })
        }

        #[unsafe(method(ideTestRunAtCursor:))]
        fn test_run_at_cursor(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.run_tests(TestCommand::RunAtCursor));
        }

        #[unsafe(method(ideTestDebugAtCursor:))]
        fn test_debug_at_cursor(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.run_tests(TestCommand::DebugAtCursor));
        }

        #[unsafe(method(ideTestRerun:))]
        fn test_rerun(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.run_tests(TestCommand::Rerun));
        }

        #[unsafe(method(ideContainerCommand:))]
        fn container_command(&self, sender: Option<&AnyObject>) {
            guarded((), || self.context().beyond().tools.container_command(self, tag_of(sender)));
        }

        #[unsafe(method(ideTerminalCommand:))]
        fn terminal_command(&self, sender: Option<&AnyObject>) {
            guarded((), || self.command_terminal(TerminalCommand::Menu, sender));
        }

        #[unsafe(method(ideTerminalContextCommand:))]
        fn terminal_context_command(&self, sender: Option<&AnyObject>) {
            guarded((), || self.command_terminal(TerminalCommand::ContextMenu, sender));
        }

        #[unsafe(method(performTextFinderAction:))]
        fn text_finder_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.command_terminal(TerminalCommand::TextFinder, sender));
        }

        #[unsafe(method(termClear:))]
        fn clear_terminal_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.command_terminal(TerminalCommand::Clear, None));
        }

        #[unsafe(method(ideTestRunAll:))]
        fn test_run_all(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.run_tests(TestCommand::RunAll));
        }

        #[unsafe(method(ideShowPanel:))]
        fn show_panel_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(panel) = Panel::from_tag(tag_of(sender)) {
                    self.sidebar().activate_panel(panel);
                    // From the keyboard the focus follows, since Tab cannot leave an editor or a terminal; into the
                    // search it follows a click too, as typing is what the search is opened for.
                    let from_menu = sender.is_some_and(|sender| sender.downcast_ref::<NSMenuItem>().is_some());
                    if from_menu || panel == Panel::Search {
                        self.sidebar().focus_panel();
                    }
                }
            });
        }

        #[unsafe(method(ideToggleActivitySymbol:))]
        fn toggle_activity_symbol_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(panel) = Panel::from_tag(tag_of(sender)) {
                    toggle_activity_symbol(self.context(), panel);
                }
            });
        }

        #[unsafe(method(ideNewWorkspace:))]
        fn new_workspace_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || workspaces::ask_for_folder(self));
        }

        #[unsafe(method(ideNextWorkspace:))]
        fn next_workspace_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || workspaces::step(self, 1));
        }

        #[unsafe(method(idePreviousWorkspace:))]
        fn previous_workspace_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || workspaces::step(self, -1));
        }

        #[unsafe(method(ideToggleInspector:))]
        fn toggle_inspector_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.inspector().toggle());
        }

        #[unsafe(method(ideNewTab:))]
        fn new_tab_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || new_tab_button::open(self));
        }

        #[unsafe(method(ideMergeAllWindows:))]
        fn merge_all_windows_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.tabs().merge());
        }

        #[unsafe(method(newWindowForTab:))]
        fn new_window_for_tab(&self, _sender: Option<&AnyObject>) {
            guarded((), || new_tab_button::open(self));
        }

        #[unsafe(method(ideFocusNextPanel:))]
        fn focus_next_panel_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(tab) = self.tabs().current() {
                    tab.focus_next_pane();
                }
            });
        }

        #[unsafe(method(ideCloseTab:))]
        fn close_tab_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || close_tab_or_front(self, closable_key_window(self.mtm())));
        }

        #[unsafe(method(ideSplitRight:))]
        fn split_right_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.panes().split_active(documents::side_with_option()));
        }

        #[unsafe(method(ideSplitBelow:))]
        fn split_below_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.panes().split_active(panes::Side::Below));
        }

        #[unsafe(method(ideClosePane:))]
        fn close_pane_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.panes().close_by_tag(sender.map(|_| tag_of(sender))));
        }

        #[unsafe(method(ideNewTabInPane:))]
        fn new_tab_in_pane_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.panes().new_tab_in_pane(tag_of(sender), sender.and_then(|s| s.downcast_ref::<NSView>())));
        }

        #[unsafe(method(ideZoomPane:))]
        fn zoom_pane_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.panes().toggle_zoom());
        }

        #[unsafe(method(ideNextPaneTab:))]
        fn next_pane_tab_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.panes().select_tab_relative(1));
        }

        #[unsafe(method(idePreviousPaneTab:))]
        fn previous_pane_tab_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.panes().select_tab_relative(-1));
        }

        #[unsafe(method(ideCloseWindow:))]
        fn close_window_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                // The command reaches the folder's window also while a panel, such as the ACP registry, is the key
                // window, which it closes then.
                let key = objc2_app_kit::NSApplication::sharedApplication(self.mtm()).keyWindow();
                match key {
                    Some(key) if !self.tabs().owns(&key) => key.performClose(None),
                    _ => self.close_window(),
                }
            });
        }

        #[unsafe(method(ideReopenClosedTab:))]
        fn reopen_closed_tab_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.tabs().reopen_closed());
        }

        #[unsafe(method(ideNextTab:))]
        fn next_tab_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.tabs().select_relative(true));
        }

        #[unsafe(method(idePreviousTab:))]
        fn previous_tab_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.tabs().select_relative(false));
        }

        #[unsafe(method(ideCloseTabButton:))]
        fn close_tab_button_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(tab) = TabId::from_tag(tag_of(sender)) {
                    self.tabs().close(tab);
                }
            });
        }

        #[unsafe(method(ideBrowserFocusAddress:))]
        fn browser_focus_address(&self, _sender: Option<&AnyObject>) {
            guarded((), || ide_ui_browser::perform(self.handle().id(), sel!(ideBrowserFocusAddress:)));
        }

        #[unsafe(method(ideBrowserReload:))]
        fn browser_reload(&self, _sender: Option<&AnyObject>) {
            guarded((), || ide_ui_browser::perform(self.handle().id(), sel!(ideBrowserReload:)));
        }

        #[unsafe(method(ideBrowserBack:))]
        fn browser_back(&self, _sender: Option<&AnyObject>) {
            guarded((), || ide_ui_browser::perform(self.handle().id(), sel!(ideBrowserBack:)));
        }

        #[unsafe(method(ideBrowserForward:))]
        fn browser_forward(&self, _sender: Option<&AnyObject>) {
            guarded((), || ide_ui_browser::perform(self.handle().id(), sel!(ideBrowserForward:)));
        }

        #[unsafe(method(ideQuickOpen:))]
        fn quick_open_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.folder().show_quick_open(""));
        }

        #[unsafe(method(ideCommandPalette:))]
        fn command_palette_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(tab) = self.tabs().current() {
                    crate::palette::open(&tab.window(), tab.content());
                }
            });
        }

        #[unsafe(method(ideProjectSymbols:))]
        fn project_symbols_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.folder().when_ready(|this| {
                    if validate::offers_symbols(this) {
                        this.folder().show_quick_open("#");
                    }
                });
            });
        }

        #[unsafe(method(ideSearchProject:))]
        fn search_project_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.folder().show_search());
        }

        #[unsafe(method(ideNewFile:))]
        fn new_file_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let size = ide_core::settings::Settings::load_user().get(&ide_core::settings::keys::FONT_SIZE);
                self.tabs().at_end(|| crate::editor::new_untitled(self, size));
            });
        }

        #[unsafe(method(ideNewTerminal:))]
        fn new_terminal_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.folder()
                    .when_ready(|this| this.tabs().at_end(|| this.context().beyond().terminals.open(this, None)));
            });
        }

        #[unsafe(method(ideNewBrowser:))]
        fn new_browser_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.tabs().at_end(|| self.open_browser()));
        }

        #[unsafe(method(ideNewAgent:))]
        fn new_agent_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(button) = sender.and_then(|s| s.downcast_ref::<objc2_app_kit::NSMenuToolbarItem>()) {
                    toolbar::agent_clicked(self, button);
                }
            });
        }

        #[unsafe(method(ideToggleInputField:))]
        fn toggle_input_field_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(item) = sender.and_then(|s| s.downcast_ref::<NSToolbarItem>()) {
                    toolbar::toggle_field(self, item);
                }
            });
        }

        #[unsafe(method(ideOpenWelcome:))]
        fn open_welcome_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.tabs().at_end(|| welcome::open(self));
            });
        }

        #[unsafe(method(ideOpenWelcomeRecent:))]
        fn open_welcome_recent_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(folder) = sender.and_then(|s| s.downcast_ref()).and_then(welcome::folder_of) {
                    crate::window::open_project_from(
                        self.context(),
                        folder,
                        Some(objc2::Message::retain(self)),
                    );
                }
            });
        }

        #[unsafe(method(ideWelcomeNewAgent:))]
        fn welcome_new_agent_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(view) = sender.and_then(|s| s.downcast_ref::<NSView>()) {
                    toolbar::agent_clicked_in(self, view);
                }
            });
        }

        #[unsafe(method(ideWelcomeNewOrder:))]
        fn welcome_new_order_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || welcome::new_order(self));
        }

        #[unsafe(method(ideWelcomeResumeSession:))]
        fn welcome_resume_session_action(&self, sender: Option<&AnyObject>) {
            guarded((), || welcome::resume_session(self, tag_of(sender)));
        }

        #[unsafe(method(ideWelcomeOpenFile:))]
        fn welcome_open_file_action(&self, sender: Option<&AnyObject>) {
            guarded((), || welcome::open_file(self, tag_of(sender)));
        }

        #[unsafe(method(ideWelcomeOpenOrder:))]
        fn welcome_open_order_action(&self, sender: Option<&AnyObject>) {
            guarded((), || welcome::open_order(self, tag_of(sender)));
        }

        #[unsafe(method(ideNewOwnThread:))]
        fn new_own_thread_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let item = sender.and_then(|s| s.downcast_ref::<NSMenuItem>());
                let represented = item.and_then(|i| i.representedObject()?.downcast::<objc2_foundation::NSString>().ok());
                let choice = represented.and_then(|r| ide_ui_agent::own_menu_choice(&r.to_string()));
                self.folder().when_ready(|this| {
                    this.tabs().at_end(|| {
                        if let Some(tab) = ide_ui_agent::open_own(this, choice) {
                            tab.focus_composer();
                        }
                    });
                });
            });
        }

        #[unsafe(method(ideOpenAgentSettings:))]
        fn open_agent_settings_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || ide_ui_settings::show_agent(self.context().settings(), self.mtm()));
        }

        #[unsafe(method(ideNewAcpThread:))]
        fn new_acp_thread_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let index = usize::try_from(tag_of(sender)).unwrap_or(usize::MAX);
                self.folder().when_ready(move |this| {
                    this.tabs().at_end(|| {
                        if let Some(tab) = ide_ui_agent::open_preset(this, index) {
                            tab.focus_composer();
                        }
                    });
                });
            });
        }

        #[unsafe(method(ideNewClaudeThread:))]
        fn new_claude_thread_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.folder().when_ready(|this| {
                    this.tabs().at_end(|| {
                        if let Some(tab) = ide_ui_agent::open_tab(this, None) {
                            tab.focus_composer();
                        }
                    });
                });
            });
        }

        #[unsafe(method(ideNewWorktreeThread:))]
        fn new_worktree_thread_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let index = usize::try_from(tag_of(sender)).unwrap_or(usize::MAX);
                self.folder()
                    .when_ready(move |this| crate::window::worktree_thread::ask_and_open(this, index));
            });
        }

        #[unsafe(method(ideFocusClaude:))]
        fn focus_claude_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || ide_ui_agent::toggle_focus(self));
        }

        #[unsafe(method(ideShowSessionSubagents:))]
        fn show_session_subagents_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || ide_ui_agent::show_work(self.context().agent(), self, ide_ui_agent::work::Part::Subagents));
        }

        #[unsafe(method(ideShowSessionBackground:))]
        fn show_session_background_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || ide_ui_agent::show_work(self.context().agent(), self, ide_ui_agent::work::Part::Background));
        }

        #[unsafe(method(idePlanComment:))]
        fn plan_comment_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || ide_ui_agent::plan::comment_from_keyboard(self.context().agent(), self));
        }
    }
);

impl WindowController {
    fn run_tests(&self, command: TestCommand) {
        self.context().beyond().tools.run_tests(self, command);
    }

    fn command_terminal(&self, command: TerminalCommand, sender: Option<&AnyObject>) {
        self.context().beyond().terminals.perform(self, command, tag_of(sender));
    }

    fn open_browser(&self) {
        let _ = ide_ui_browser::open_tab(self.mtm(), self.handle().id(), None);
    }

    /// Runs `f` with this window's controller once the main queue gets to it, if the window is still open.
    fn later(&self, f: impl FnOnce(&WindowController) + Send + 'static) {
        deliver(self.id(), f);
    }

    pub(crate) fn id(&self) -> WindowId {
        self.ivars().id
    }

    /// The window as the feature crates know it: a workspace with the same number (G6 of phase 15).
    pub(crate) fn handle(&self) -> ide_ui_common::workspace_host::Workspace {
        ide_ui_common::workspace_host::Workspace::new(ide_ui_common::workbench::workspace_of(self.id()))
    }

    pub(crate) fn context(&self) -> &Rc<AppContext> {
        &self.ivars().context
    }

    /// Marks an action whose input came now, which misses its tick unless its frame is committed within a refresh
    /// (SN-M2), and which the updates that may wait let go first (E331).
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

/// The tag of the control or menu item that sent an action.
fn tag_of(sender: Option<&AnyObject>) -> isize {
    let Some(sender) = sender else { return -1 };
    if let Some(item) = sender.downcast_ref::<NSMenuItem>() {
        return item.tag();
    }
    sender.downcast_ref::<NSControl>().map_or(-1, |control| control.tag())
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

/// The menu bar's browser commands, which the browser tab in front answers.
fn browser_commands() -> [Sel; 4] {
    [
        sel!(ideBrowserFocusAddress:),
        sel!(ideBrowserReload:),
        sel!(ideBrowserBack:),
        sel!(ideBrowserForward:),
    ]
}

impl WindowController {
    /// The identifier that keeps the window tabs of this window together, and those of other windows out (E56).
    pub(in crate::window) fn tabbing_identifier(&self) -> String {
        format!("folder {:p}", self)
    }

    /// Shows `text` at the foot of the documents of the tab in front for a few seconds.
    pub(crate) fn show_notice(&self, text: &str) {
        let Some(tab) = self.tabs().current() else { return };
        self.ivars().notice.show(self.mtm(), tab.content(), text);
    }

    /// Brings the window to the front, as the workspace that shows if it is off screen (E202).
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
