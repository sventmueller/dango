//! The workspaces panel of a folder window: a row the iPhone trusted, the headings of added servers and their menus,
//! and a host that leaves the servers' parts to the panel's defaults.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use ide_ui_common::workspace_host::WorkspaceId;
use ide_ui_workspaces::panel::{
    Host, OpenHost, RemoteAction, Row, RowsHost, Section, ServersHost, Status, WorkspacesHost, WorkspacesPanel,
};
use ide_ui_workspaces::{Connection, Remote};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DowncastTarget, MainThreadMarker, MainThreadOnly, msg_send, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSEvent, NSEventModifierFlags, NSEventType, NSMenu, NSScrollView, NSTableView, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use splat_i18n::t;

use crate::fixture::{button, click};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Asked {
    Removed(u64),
    Revoked(u64),
    CreateOn(String),
    ShownKept(String),
    RemovedServer(String),
    AddServer,
}

/// A window with this Mac's workspaces and one added server's.
struct Window {
    rows: RefCell<Vec<Row>>,
    sections: RefCell<Vec<Section>>,
    asked: RefCell<Vec<Asked>>,
}

impl RowsHost for Window {
    fn rows(&self) -> Vec<Row> {
        self.rows.borrow().clone()
    }
    fn sections(&self) -> Vec<Section> {
        self.sections.borrow().clone()
    }
}

impl WorkspacesHost for Window {
    fn show(&self, _workspace: WorkspaceId) {}
    fn name(&self, _workspace: WorkspaceId) -> Option<String> {
        None
    }
    fn rename(&self, _workspace: WorkspaceId, _name: &str) {}
    fn move_to(&self, _workspace: WorkspaceId, _index: usize) {}
    fn remove(&self, workspace: WorkspaceId) {
        self.asked.borrow_mut().push(Asked::Removed(workspace.get()));
    }
    fn connection(&self, _workspace: WorkspaceId, _action: RemoteAction) {}
    fn revoke_trust(&self, workspace: WorkspaceId) {
        self.asked.borrow_mut().push(Asked::Revoked(workspace.get()));
    }
}

impl OpenHost for Window {
    fn open(&self, _folder: PathBuf) {}
    fn recent_folders(&self) -> Vec<PathBuf> {
        Vec::new()
    }
    fn open_remote(&self) {}
}

impl ServersHost for Window {
    fn add_server(&self) {
        self.asked.borrow_mut().push(Asked::AddServer);
    }
    fn create_on(&self, server: &str) {
        self.asked.borrow_mut().push(Asked::CreateOn(server.into()));
    }
    fn keeps(&self, _server: &str) -> bool {
        true
    }
    fn show_kept(&self, server: &str) {
        self.asked.borrow_mut().push(Asked::ShownKept(server.into()));
    }
    fn remove_server(&self, server: &str) {
        self.asked.borrow_mut().push(Asked::RemovedServer(server.into()));
    }
}

/// A window that knows nothing of servers or the iPhone, as the host of a window before them.
struct Plain(Vec<Row>);

impl RowsHost for Plain {
    fn rows(&self) -> Vec<Row> {
        self.0.clone()
    }
}

impl WorkspacesHost for Plain {
    fn show(&self, _workspace: WorkspaceId) {}
    fn name(&self, _workspace: WorkspaceId) -> Option<String> {
        None
    }
    fn rename(&self, _workspace: WorkspaceId, _name: &str) {}
    fn move_to(&self, _workspace: WorkspaceId, _index: usize) {}
    fn remove(&self, _workspace: WorkspaceId) {}
    fn connection(&self, _workspace: WorkspaceId, _action: RemoteAction) {}
}

impl OpenHost for Plain {
    fn open(&self, _folder: PathBuf) {}
    fn recent_folders(&self) -> Vec<PathBuf> {
        Vec::new()
    }
    fn open_remote(&self) {}
}

impl ServersHost for Plain {}

fn row(id: u64, title: &str, trusted_on_phone: bool) -> Row {
    Row {
        id: WorkspaceId::new(id),
        title: title.into(),
        folder: Some(PathBuf::from("/src").join(title)),
        remote: None,
        status: Status::Quiet,
        shown: id == 1,
        trusted_on_phone,
    }
}

/// The panel in a window of its own that never shows, laid out with its rows.
struct Shown {
    panel: Retained<WorkspacesPanel>,
    window: Retained<NSWindow>,
    table: Retained<NSTableView>,
}

impl Shown {
    fn new(mtm: MainThreadMarker, host: Rc<dyn Host>) -> Shown {
        let panel = WorkspacesPanel::new(mtm, host);
        // SAFETY: NSWindow's designated initializer on a newly allocated window.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(320.0, 480.0)),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setContentView(Some(panel.view()));
        let table = downcast::<NSScrollView>(panel.view())
            .documentView()
            .map(|view| downcast::<NSTableView>(&view))
            .expect("the list is a table");
        panel.refresh();
        window.contentView().expect("the list").layoutSubtreeIfNeeded();
        table.sizeLastColumnToFit();
        Shown { panel, window, table }
    }

    /// The menu of row `row` as a right click on it fills it.
    fn menu(&self, row: isize) -> Retained<NSMenu> {
        let rect = self.table.rectOfRow(row);
        let middle = NSPoint::new(rect.origin.x + 10.0, rect.origin.y + rect.size.height / 2.0);
        let at = self.table.convertPoint_toView(middle, None);
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            NSEventType::RightMouseDown,
            at,
            NSEventModifierFlags::empty(),
            0.0,
            self.window.windowNumber(),
            None,
            0,
            1,
            1.0,
        )
        .expect("a right click");
        let menu = self.table.menuForEvent(&event).expect("the rows have a menu");
        assert_eq!(self.table.clickedRow(), row, "the click hit row {row}");
        // SAFETY: The menu delegate's method, with the table's own menu, as AppKit calls it before the menu shows.
        let () = unsafe { msg_send![&*self.panel, menuNeedsUpdate: &*menu] };
        menu
    }

    fn titles(&self, row: isize) -> Vec<String> {
        let menu = self.menu(row);
        (0..menu.numberOfItems())
            .filter_map(|at| menu.itemAtIndex(at))
            .filter(|item| !item.isSeparatorItem())
            .map(|item| item.title().to_string())
            .collect()
    }

    /// Chooses `title` in row `row`'s menu.
    fn choose(&self, row: isize, title: &str) {
        let menu = self.menu(row);
        let at = menu.indexOfItemWithTitle(&NSString::from_str(title));
        assert!(at >= 0, "row {row}'s menu has {title}");
        menu.performActionForItemAtIndex(at);
    }

    fn tooltip(&self, row: isize) -> Option<String> {
        let cell = self.table.viewAtColumn_row_makeIfNecessary(0, row, true)?;
        cell.toolTip().map(|tip| tip.to_string())
    }
}

pub(crate) fn run(mtm: MainThreadMarker) {
    servers(mtm);
    changes_while_a_menu_shows(mtm);
    defaults(mtm);
}

/// A row the iPhone trusted and the headings of this Mac and an added server.
fn servers(mtm: MainThreadMarker) {
    let remote = Row {
        folder: None,
        remote: Some(Remote {
            account: "me@box".into(),
            folder: "/srv".into(),
            connection: Connection::Connected,
        }),
        ..row(7, "box", false)
    };
    let host = Rc::new(Window {
        rows: RefCell::new(vec![row(1, "dango", true), row(2, "tapa", false)]),
        sections: RefCell::new(vec![Section {
            server: "me@box".into(),
            title: "box".into(),
            detail: None,
            why: None,
            takes_new: true,
            rows: vec![remote],
        }]),
        asked: RefCell::default(),
    });
    let shown = Shown::new(mtm, host.clone());
    assert_eq!(shown.table.numberOfRows(), 5, "two headings and three workspaces");
    assert_eq!(shown.table.selectedRow(), 1, "the workspace that shows is selected");

    let revoke = t("Vertrauen vom iPhone entziehen");
    assert!(
        shown.titles(1).contains(&revoke.to_string()),
        "a row the iPhone trusted can lose that trust"
    );
    assert!(
        !shown.titles(2).contains(&revoke.to_string()),
        "another row has nothing to lose"
    );
    let phone = t("Vom iPhone vertraut");
    assert!(
        shown.tooltip(1).is_some_and(|tip| tip.contains(phone)),
        "the trusted row's tooltip says so"
    );
    assert!(shown.tooltip(2).is_some_and(|tip| !tip.contains(phone)));
    shown.choose(1, revoke);
    assert_eq!(host.asked.take(), [Asked::Revoked(1)]);

    assert!(shown.titles(0).is_empty(), "this Mac's heading has no menu");
    assert_eq!(
        shown.titles(3),
        [
            t("Neuer Arbeitsbereich …"),
            t("Automationen und Abos …"),
            t("Server entfernen")
        ],
        "a server's heading makes a workspace there, shows what the server keeps or forgets it"
    );
    shown.choose(3, t("Neuer Arbeitsbereich …"));
    shown.choose(3, t("Automationen und Abos …"));
    shown.choose(3, t("Server entfernen"));
    let heading = shown
        .table
        .viewAtColumn_row_makeIfNecessary(0, 3, true)
        .expect("the heading has a cell");
    click(&button(&heading, sel!(ideWorkspaceCreateOn:)));
    let none: Option<&AnyObject> = None;
    // SAFETY: The action of "Server hinzufügen …" in the menu of "+", sent without a sender.
    let () = unsafe { msg_send![&*shown.panel, ideWorkspaceAddServer: none] };
    assert_eq!(
        host.asked.take(),
        [
            Asked::CreateOn("me@box".into()),
            Asked::ShownKept("me@box".into()),
            Asked::RemovedServer("me@box".into()),
            Asked::CreateOn("me@box".into()),
            Asked::AddServer,
        ]
    );
}

/// The list changes between the opening of a menu and the choice in it: the choice is about what was clicked.
fn changes_while_a_menu_shows(mtm: MainThreadMarker) {
    let section = |server: &str| Section {
        server: server.into(),
        title: server.into(),
        detail: None,
        why: None,
        takes_new: true,
        rows: Vec::new(),
    };
    let host = Rc::new(Window {
        rows: RefCell::new(vec![row(1, "a", false), row(2, "b", false), row(3, "c", false)]),
        sections: RefCell::new(vec![section("one"), section("two")]),
        asked: RefCell::default(),
    });
    let shown = Shown::new(mtm, host.clone());
    let choose = |menu: &NSMenu, title: &str| {
        menu.performActionForItemAtIndex(menu.indexOfItemWithTitle(&NSString::from_str(title)));
    };
    let remove = t("Arbeitsbereich entfernen");
    let of_b = shown.menu(2);
    host.rows.borrow_mut().remove(0);
    shown.panel.refresh();
    choose(&of_b, remove);
    assert_eq!(host.asked.take(), [Asked::Removed(2)], "not the one now in its row");
    let of_two = shown.menu(4);
    host.sections.borrow_mut().remove(0);
    shown.panel.refresh();
    choose(&of_two, t("Server entfernen"));
    assert_eq!(host.asked.take(), [Asked::RemovedServer("two".into())]);

    let of_c = shown.menu(2);
    host.rows.borrow_mut().pop();
    shown.panel.refresh();
    choose(&of_c, remove);
    assert!(host.asked.take().is_empty(), "a workspace gone meanwhile");
}

/// A host that keeps the defaults lists no headings and does nothing on the servers' items.
fn defaults(mtm: MainThreadMarker) {
    let host = Rc::new(Plain(vec![row(1, "dango", true), row(2, "tapa", false)]));
    assert!(host.sections().is_empty());
    host.add_server();
    host.create_on("me@box");
    host.show_kept("me@box");
    assert!(!host.keeps("me@box"));
    host.remove_server("me@box");
    host.revoke_trust(WorkspaceId::new(1));

    let shown = Shown::new(mtm, host);
    assert_eq!(shown.table.numberOfRows(), 2, "without servers there are no headings");
    shown.choose(0, t("Vertrauen vom iPhone entziehen"));
    let none: Option<&AnyObject> = None;
    // SAFETY: The action of "Server hinzufügen …" in the menu of "+", sent without a sender.
    let () = unsafe { msg_send![&*shown.panel, ideWorkspaceAddServer: none] };
}

fn downcast<T: DowncastTarget>(view: &objc2_app_kit::NSView) -> Retained<T> {
    objc2::Message::retain(view)
        .downcast::<T>()
        .expect("a view of the expected kind")
}
