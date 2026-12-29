//! What the windows ask of the parts of the app above them (`crate::window::beyond`), answered by those parts.

use std::path::Path;
use std::rc::Rc;

use ide_factory::{OrderId, Station};
use ide_ui_common::workspace_host::TabId;
use ide_ui_terminal::TerminalView;
use ide_wire::WorkspaceEntry;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSMenuItem, NSToolbarItem};
use splat_i18n::t;

use super::central::Central;
use super::documents::Documents;
use super::folders::Folders;
use super::parts::PARTS;
use crate::window::beyond::{
    Beyond, OrdersHost, ServerTabsHost, TerminalCommand, TerminalsHost, TestCommand, Then, ToolsHost, WorkspacesHost,
};
use crate::window::{AppContext, WindowController, toolbar};
use crate::{server_workspaces, servers, terminal};

/// Everything the windows ask.
pub(crate) const BEYOND: Beyond = Beyond {
    documents: &Documents,
    central: &Central,
    server_tabs: &ServerTabs,
    terminals: &Terminals,
    tools: &Tools,
    orders: &Orders,
    workspaces: &Workspaces,
    folders: Folders::of,
    parts: PARTS,
};

struct ServerTabs;

impl ServerTabsHost for ServerTabs {
    fn may_go(
        &self,
        controller: &WindowController,
        documents: &[(&WindowController, TabId)],
        then: Box<dyn FnOnce(&WindowController)>,
    ) -> bool {
        crate::server_tabs::keep_before(controller, documents, then)
    }

    fn follow(&self, cx: &AppContext) {
        crate::server_tabs::follow(cx);
    }

    fn follow_all(&self, cx: &AppContext) {
        crate::server_tabs::follow_all(cx);
    }

    fn start_terminal(&self, cx: &AppContext, view: &TerminalView, env: &[(String, String)]) -> bool {
        crate::server_tabs::start_terminal(cx, view, env)
    }
}

struct Terminals;

impl TerminalsHost for Terminals {
    fn open(&self, controller: &WindowController, folder: Option<&Path>) {
        terminal::open_tab(controller, folder);
    }

    fn open_passing(&self, controller: &WindowController, folder: &Path, title: &str, line: String) {
        terminal::open_passing(controller, folder, title, line);
    }

    fn running_in(&self, controller: &WindowController) -> Vec<String> {
        terminal::running_in(controller)
    }

    fn of_document(&self, controller: &WindowController, id: TabId) -> Option<Retained<TerminalView>> {
        terminal::of_document(controller, id)
    }

    fn toggle_input_field(&self, controller: &WindowController, view: &TerminalView) {
        terminal::toggle_input_field(controller, view);
    }

    fn perform(&self, controller: &WindowController, command: TerminalCommand, tag: isize) {
        match command {
            TerminalCommand::Menu => terminal::perform(controller, tag),
            TerminalCommand::ContextMenu => terminal::perform_on_view(controller, tag),
            TerminalCommand::TextFinder => terminal::text_finder(controller, tag),
            TerminalCommand::Clear => terminal::clear(controller),
        }
    }

    fn validate(&self, controller: &WindowController, item: &NSMenuItem) -> Option<bool> {
        terminal::validate(controller, item)
    }

    fn came_to_front(&self, controller: &WindowController) {
        terminal::came_to_front(controller);
    }

    fn trust_changed(&self, cx: &AppContext, root: &Path) {
        crate::server_tabs::trust_changed(cx, root);
    }
}

struct Tools;

impl ToolsHost for Tools {
    fn run_tests(&self, controller: &WindowController, command: TestCommand) {
        match command {
            TestCommand::RunAtCursor => crate::tests_panel::run_at_cursor(controller),
            TestCommand::DebugAtCursor => crate::tests_panel::debug_at_cursor(controller),
            TestCommand::Rerun => crate::tests_panel::rerun(controller),
            TestCommand::RunAll => crate::tests_panel::run_all(controller),
        }
    }

    fn container_command(&self, controller: &WindowController, tag: isize) {
        crate::containers_panel::perform(controller, tag);
    }

    fn container_command_works(&self, controller: &WindowController, item: &NSMenuItem) -> bool {
        crate::containers_panel::validate(controller, item)
    }

    fn toolbar_item(&self, controller: &WindowController, id: &str) -> Option<Retained<NSToolbarItem>> {
        match id {
            toolbar::ACTIVITY => Some(crate::activity::toolbar_item(controller)),
            toolbar::NAVIGATION => Some(crate::navigation::toolbar_item(controller)),
            _ => None,
        }
    }

    fn draw_gutters(&self, controller: &WindowController) {
        crate::debug::refresh_editors(controller);
    }
}

struct Orders;

impl OrdersHost for Orders {
    fn may_close(&self, controller: &WindowController, mtm: MainThreadMarker) -> bool {
        crate::leitstand::may_close(controller.context(), controller, mtm)
    }

    fn would_pause(&self, controller: &WindowController) -> Vec<String> {
        crate::leitstand::would_pause(controller.context(), controller)
    }

    fn open_orders(&self, cx: &AppContext, root: &Path) -> Vec<(OrderId, String, Station)> {
        let Some(panel) = crate::leitstand::factory(cx, root).panel() else {
            return Vec::new();
        };
        (panel.groups().iter())
            .filter(|(station, _)| *station != Station::Done)
            .flat_map(|(_, rows)| rows.iter())
            .map(|row| (row.id().clone(), row.title().to_string(), row.station()))
            .collect()
    }
}

struct Workspaces;

impl WorkspacesHost for Workspaces {
    fn ensure(&self, cx: &Rc<AppContext>, folder: &Path, then: Then) {
        server_workspaces::ensure(cx, folder, then);
    }

    fn trust(&self, cx: &Rc<AppContext>, folder: &Path, then: Then) {
        server_workspaces::trust(cx, folder, then);
    }

    fn revoke_trust(&self, cx: &AppContext, id: String) {
        server_workspaces::revoke(cx, id);
    }

    fn rename(&self, cx: &AppContext, id: &str, name: &str) {
        server_workspaces::rename(cx, id, name);
    }

    fn move_to(&self, cx: &AppContext, id: &str, after: Option<&str>, before: Option<&str>) {
        server_workspaces::move_to(cx, id, after, before);
    }

    fn remove(&self, cx: &AppContext, server: Option<String>, id: String) {
        server_workspaces::remove_on(cx, server, id);
    }

    fn remove_closed(&self, cx: &AppContext, server: Option<String>, id: String) {
        server_workspaces::remove_closed(cx, server, id);
    }

    fn refuse_change(&self, cx: &AppContext) {
        server_workspaces::failed(
            t("Die Liste der Arbeitsbereiche ließ sich nicht ändern"),
            &server_workspaces::why_not_live(cx),
        );
    }

    fn open_entry(&self, front: &WindowController, server: &str, entry: &WorkspaceEntry) {
        servers::open_entry(front, server, entry);
    }

    fn ask_to_add_server(&self, controller: &WindowController) {
        servers::ask_to_add(controller);
    }

    fn create_on(&self, controller: &WindowController, server: &str) {
        servers::create_in(controller, server);
    }

    fn keeps(&self, cx: &AppContext, server: &str) -> bool {
        servers::kept::has_accounts(cx, server)
    }

    fn show_kept(&self, controller: &WindowController, server: &str) {
        ide_ui_settings::show_kept(controller.context().settings(), server, controller.mtm());
    }

    fn remove_server(&self, cx: &AppContext, server: &str) {
        servers::remove(cx, server);
    }
}
