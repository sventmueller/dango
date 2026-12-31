//! What the window and the terminals in it ask of the parts of the app that stand above it, each group behind a trait of its own: `crate::host`
//! answers them and the launch installs them before the first window opens, so the window names none of those parts.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use ide_factory::{OrderId, Station};
use ide_layout::Tab;
use ide_ui_common::workspace_host::{TabId, TabKind};
use ide_ui_terminal::TerminalView;
use ide_wire::WorkspaceEntry;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSMenuItem, NSToolbarItem, NSView};

use super::{AppContext, Back, Part, WindowController};
use crate::project::FollowsFolder;

/// The documents whose kinds the window does not know: how they are kept in a layout, come back and go.
pub(crate) trait DocumentsHost {
    /// How the document `id` of `kind` opens again, if it can.
    fn kept(&self, controller: &WindowController, id: TabId, kind: TabKind, key: Option<&str>) -> Option<Tab>;

    /// [`DocumentsHost::kept`] for a document the user closes, whose terminal ends with it and comes back as a new shell.
    fn kept_closed(&self, controller: &WindowController, id: TabId, kind: TabKind, key: Option<&str>) -> Option<Tab>;

    /// Whether `tab` is of a kind the user opens by hand also in a folder not trusted: a shell.
    fn needs_no_trust(&self, tab: &Tab) -> bool;

    /// Opens `tab` of the folder at `root` again, whether it opened; none for a kind the window opens itself. What runs
    /// something the folder configures opens only when `trusted`.
    fn reopen(&self, controller: &WindowController, tab: &Tab, root: &Path, trusted: bool) -> Option<bool>;

    fn closing(&self, controller: &WindowController, id: TabId);
}

/// The lists of tabs the servers keep for the windows.
pub(crate) trait ServerTabsHost {
    /// Whether `documents` may close now; otherwise `then` runs once the server's list knows that they close.
    fn may_go(
        &self,
        controller: &WindowController,
        documents: &[(&WindowController, TabId)],
        then: Box<dyn FnOnce(&WindowController)>,
    ) -> bool;

    /// The windows' tabs came back or changed, so the server's list is compared with them.
    fn follow(&self, cx: &AppContext);

    /// [`ServerTabsHost::follow`], for the lists of the servers on other machines too.
    fn follow_all(&self, cx: &AppContext);

    /// Starts the shell of `view` with `env` as a tab of the server, if that keeps the tabs; whether it does.
    fn start_terminal(&self, cx: &AppContext, view: &TerminalView, env: &[(String, String)]) -> bool;
}

pub(crate) trait TerminalsHost {
    fn open(&self, controller: &WindowController, folder: Option<&Path>);

    /// Opens a terminal titled `title` in `folder` that runs `line` once and is not kept for the next launch.
    fn open_passing(&self, controller: &WindowController, folder: &Path, title: &str, line: String);

    fn running_in(&self, controller: &WindowController) -> Vec<String>;

    fn of_document(&self, controller: &WindowController, id: TabId) -> Option<Retained<TerminalView>>;

    fn toggle_input_field(&self, controller: &WindowController, view: &TerminalView);

    fn perform(&self, controller: &WindowController, command: TerminalCommand, tag: isize);

    /// Whether the terminal command of `item` works now; none when it is none.
    fn validate(&self, controller: &WindowController, item: &NSMenuItem) -> Option<bool>;

    /// The terminals in front lose the dot that asked for attention.
    fn came_to_front(&self, controller: &WindowController);

    fn trust_changed(&self, cx: &AppContext, root: &Path);
}

#[derive(Clone, Copy)]
pub(crate) enum TerminalCommand {
    Menu,
    ContextMenu,
    TextFinder,
    Clear,
}

/// The tests, containers and other tools whose commands and buttons the window carries.
pub(crate) trait ToolsHost {
    fn run_tests(&self, controller: &WindowController, command: TestCommand);

    fn container_command(&self, controller: &WindowController, tag: isize);

    fn container_command_works(&self, controller: &WindowController, item: &NSMenuItem) -> bool;

    fn toolbar_item(&self, controller: &WindowController, id: &str) -> Option<Retained<NSToolbarItem>>;

    /// Every part took up the folder, so the gutters drawn before that get the marks they lack.
    fn draw_gutters(&self, controller: &WindowController);
}

#[derive(Clone, Copy)]
pub(crate) enum TestCommand {
    RunAtCursor,
    DebugAtCursor,
    Rerun,
    RunAll,
}

pub(crate) trait OrdersHost {
    /// Whether the window may close as far as orders go, asking the user when some would pause.
    fn may_close(&self, controller: &WindowController, mtm: MainThreadMarker) -> bool;

    /// The names of the running orders that would pause without this window.
    fn would_pause(&self, controller: &WindowController) -> Vec<String>;

    /// The orders of the folder at `root` that are not done.
    fn open_orders(&self, cx: &AppContext, root: &Path) -> Vec<(OrderId, String, Station)>;
}

/// What runs once a question to a server is answered.
pub(crate) type Then = Box<dyn FnOnce(&Rc<AppContext>)>;

/// The changes to the workspaces that servers list; `server` is the key of an added one, none for this Mac's.
pub(crate) trait WorkspacesHost {
    /// Runs `then` once `folder` is a workspace on this Mac's server.
    fn ensure(&self, cx: &Rc<AppContext>, folder: &Path, then: Then);

    fn trust(&self, cx: &Rc<AppContext>, folder: &Path, then: Then);

    fn revoke_trust(&self, cx: &AppContext, id: String);

    fn rename(&self, cx: &AppContext, id: &str, name: &str);

    fn move_to(&self, cx: &AppContext, id: &str, after: Option<&str>, before: Option<&str>);

    /// Takes workspace `id`, which has no window, off its server's list.
    fn remove(&self, cx: &AppContext, server: Option<String>, id: String);

    /// [`WorkspacesHost::remove`] for a workspace whose window just closed.
    fn remove_closed(&self, cx: &AppContext, server: Option<String>, id: String);

    /// Tells the user why the list cannot change now.
    fn refuse_change(&self, cx: &AppContext);

    fn open_entry(&self, front: &WindowController, server: &str, entry: &WorkspaceEntry);

    fn ask_to_add_server(&self, controller: &WindowController);

    fn create_on(&self, controller: &WindowController, server: &str);

    /// Whether `server` keeps automations or accounts to show.
    fn keeps(&self, cx: &AppContext, server: &str) -> bool;

    fn show_kept(&self, controller: &WindowController, server: &str);

    fn remove_server(&self, cx: &AppContext, server: &str);
}

/// The tabs of the central workspace that the menus open.
#[derive(Clone, Copy)]
pub(crate) enum CentralList {
    Tasks,
    Plans,
}

/// The central workspace, whose content the window does not know.
pub(crate) trait CentralHost {
    /// What the central workspace's fixed tab shows in the window of `controller`.
    fn page(&self, controller: &WindowController) -> Retained<NSView>;
    /// What waits, runs and comes next in every project, for the sidebar of the window of `controller`.
    fn overview(&self, controller: &WindowController) -> Retained<NSView>;
    /// Shows of `overview` the part that `other`, that of the window whose place it takes, shows.
    fn stand_as(&self, overview: &NSView, other: &NSView);
    /// The automations, for the central workspace's inspector in the window of `controller`.
    fn automations(&self, controller: &WindowController) -> Retained<NSView>;
    /// Puts the keyboard's focus where the user writes on `page`, what [`CentralHost::page`] made.
    fn write(&self, page: &NSView);
    /// Opens the tab `list` in the central workspace `controller`, or brings it to the front.
    fn show_list(&self, controller: &WindowController, list: CentralList);
}

/// Everything the window asks of the parts above it.
#[derive(Clone, Copy)]
pub(crate) struct Beyond {
    pub(crate) documents: &'static dyn DocumentsHost,
    pub(crate) server_tabs: &'static dyn ServerTabsHost,
    pub(crate) terminals: &'static dyn TerminalsHost,
    pub(crate) tools: &'static dyn ToolsHost,
    pub(crate) orders: &'static dyn OrdersHost,
    pub(crate) workspaces: &'static dyn WorkspacesHost,
    pub(crate) central: &'static dyn CentralHost,
    /// What follows the changes on disk below a window's folder, in the app the way leads back to.
    pub(crate) folders: fn(Back) -> Arc<dyn FollowsFolder>,
    /// What lives as long as a window shows its folder, in the order it attaches.
    pub(crate) parts: &'static [Part],
}
