//! The workspaces panel among a folder window's panels: the workspaces that share the window's place, with the one
//! that shows selected; a click shows another, dragging orders them, the context menu renames, reveals, copies the
//! path and removes, and "+" in the title row adds a folder or a remote workspace, whose row's menu opens, closes and
//! edits its connection.

mod host;
mod menus;
mod pinned;
mod rows;
#[cfg(feature = "selftest")]
mod selftest_probe;

use std::cell::{OnceCell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use ide_ui_common::source::{TableRows, TableSource};
use ide_ui_common::util::{guarded, ns, set_action};
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSDragOperation, NSDraggingInfo, NSMenu, NSMenuDelegate, NSMenuItem, NSPasteboardItem, NSScrollView, NSStackView,
    NSTableView, NSTableViewDropOperation, NSView,
};
use objc2_foundation::{NSArray, NSIndexSet, NSMutableIndexSet, NSObjectProtocol};
use splat_i18n::t;

pub use host::{Host, OpenHost, RemoteAction, RowsHost, Section, ServersHost, WorkspacesHost};
pub use menus::choose_folder;
pub use rows::{Row, Status};

/// The type a dragged row carries, its workspace's id, which only this list reads.
const ROW_TYPE: &str = "ide.workspace.row";

pub struct Ivars {
    /// The window whose sidebar holds the panel.
    host: Rc<dyn Host>,
    ui: OnceCell<Ui>,
    items: RefCell<Vec<rows::Item>>,
}

struct Ui {
    scroll: Retained<NSScrollView>,
    table: Retained<NSTableView>,
    header: Retained<NSStackView>,
    pinned: pinned::Pinned,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `WorkspacesPanel` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEWorkspacesPanel"]
    #[ivars = Ivars]
    /// The workspaces panel of a folder window, the data source and delegate of its list.
    pub struct WorkspacesPanel;

    unsafe impl NSObjectProtocol for WorkspacesPanel {}

    unsafe impl NSMenuDelegate for WorkspacesPanel {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            guarded((), || self.fill_context_menu(menu, self.ui().table.clickedRow()));
        }
    }

    impl WorkspacesPanel {
        #[unsafe(method(ideWorkspaceClicked:))]
        fn clicked(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(target) = self.member_at(self.ui().table.clickedRow()) {
                    self.workspaces_host().show(target.id);
                }
            });
        }

        #[unsafe(method(ideWorkspacePinnedClicked:))]
        fn pinned_clicked(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.workspaces_host().show_pinned());
        }

        #[unsafe(method(ideWorkspaceDoubleClicked:))]
        fn double_clicked(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if self.workspaces_host().double_click_renames()
                    && let Some(target) = self.target_of(sender)
                {
                    menus::rename(self, &target);
                }
            });
        }

        #[unsafe(method(ideWorkspaceRename:))]
        fn rename_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(target) = self.target_of(sender) {
                    menus::rename(self, &target);
                }
            });
        }

        #[unsafe(method(ideWorkspaceReveal:))]
        fn reveal_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(folder) = self.target_of(sender).and_then(|target| target.folder) {
                    menus::reveal(&folder);
                }
            });
        }

        #[unsafe(method(ideWorkspaceCopyPath:))]
        fn copy_path_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(folder) = self.target_of(sender).and_then(|target| target.folder) {
                    menus::copy_text(&folder.to_string_lossy());
                }
            });
        }

        #[unsafe(method(ideWorkspaceRevokeTrust:))]
        fn revoke_trust_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(target) = self.target_of(sender) {
                    self.workspaces_host().revoke_trust(target.id);
                }
            });
        }

        #[unsafe(method(ideWorkspaceRemove:))]
        fn remove_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(target) = self.target_of(sender) {
                    self.workspaces_host().remove(target.id);
                }
            });
        }

        #[unsafe(method(ideWorkspacesPlus:))]
        fn plus_action(&self, sender: Option<&NSView>) {
            guarded((), || {
                if let Some(button) = sender {
                    menus::new_workspace_menu(self).popUpMenuPositioningItem_atLocation_inView(
                        None,
                        objc2_foundation::NSPoint::new(0.0, button.frame().size.height + 4.0),
                        Some(button),
                    );
                }
            });
        }

        #[unsafe(method(ideWorkspaceOpenRecent:))]
        fn open_recent_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let item = sender.and_then(|s| s.downcast_ref::<NSMenuItem>());
                if let Some(path) = item.and_then(menus::subject) {
                    self.open(PathBuf::from(path));
                }
            });
        }

        #[unsafe(method(ideWorkspaceRemote:))]
        fn remote_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_host().open_remote());
        }

        #[unsafe(method(ideWorkspaceReconnect:))]
        fn reconnect_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.act_on_connection(sender, RemoteAction::Reconnect));
        }

        #[unsafe(method(ideWorkspaceDisconnect:))]
        fn disconnect_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.act_on_connection(sender, RemoteAction::Disconnect));
        }

        #[unsafe(method(ideWorkspaceEditConnection:))]
        fn edit_connection_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.act_on_connection(sender, RemoteAction::Edit));
        }

        #[unsafe(method(ideWorkspaceServer:))]
        fn server_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.act_on_connection(sender, RemoteAction::Server));
        }

        #[unsafe(method(ideWorkspaceCreateOn:))]
        fn create_on_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(server) = self.server_of(sender) {
                    self.servers_host().create_on(&server);
                }
            });
        }

        #[unsafe(method(ideWorkspaceShowKept:))]
        fn show_kept_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(server) = self.server_of(sender) {
                    self.servers_host().show_kept(&server);
                }
            });
        }

        #[unsafe(method(ideWorkspaceRemoveServer:))]
        fn remove_server_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(server) = self.server_of(sender) {
                    self.servers_host().remove_server(&server);
                }
            });
        }

        #[unsafe(method(ideWorkspaceAddServer:))]
        fn add_server_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.servers_host().add_server());
        }

        #[unsafe(method(ideWorkspaceChooseFolder:))]
        fn choose_folder_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(folder) = menus::choose_folder(self.mtm()) {
                    self.open(folder);
                }
            });
        }
    }
);

impl WorkspacesPanel {
    /// The panel of `host`'s window, with its list and the "+" of its title row.
    pub fn new(mtm: MainThreadMarker, host: Rc<dyn Host>) -> Retained<WorkspacesPanel> {
        let ivars = Ivars {
            host,
            ui: OnceCell::new(),
            items: RefCell::default(),
        };
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let panel: Retained<WorkspacesPanel> =
            unsafe { msg_send![super(WorkspacesPanel::alloc(mtm).set_ivars(ivars)), init] };
        let _ = panel.ivars().ui.set(panel.build(mtm));
        panel
    }

    fn build(&self, mtm: MainThreadMarker) -> Ui {
        let table = NSTableView::initWithFrame(NSTableView::alloc(mtm), ide_ui_common::panel::LIST_FRAME);
        let scroll = ide_ui_common::panel::source_list_table(mtm, &table, "workspaces", t("Arbeitsbereiche"));
        // The source list draws its selection itself, short of the name that lines up with the title.
        table.setStyle(objc2_app_kit::NSTableViewStyle::FullWidth);
        table.setBackgroundColor(&objc2_app_kit::NSColor::clearColor());
        rows::follow_row_height(&table);
        TableSource::attach(&table, self, panel_rows());
        set_action(&table, self, sel!(ideWorkspaceClicked:));
        ide_ui_common::util::set_double_action(&table, self, sel!(ideWorkspaceDoubleClicked:));
        table.registerForDraggedTypes(&NSArray::from_retained_slice(&[ns(ROW_TYPE)]));
        table.setDraggingSourceOperationMask_forLocal(NSDragOperation::Move, true);
        ide_ui_common::util::context_menu(mtm, &table, self);
        let header = ide_ui_common::panel::header_row(mtm);
        let me: &AnyObject = self.as_ref();
        header.addArrangedSubview(&ide_ui_common::panel::header_button(
            mtm,
            "plus",
            t("Neuer Arbeitsbereich"),
            Some(me),
            sel!(ideWorkspacesPlus:),
        ));
        let pinned = pinned::Pinned::new(mtm, me, sel!(ideWorkspacePinnedClicked:));
        Ui {
            scroll,
            table,
            header,
            pinned,
        }
    }

    fn rows_host(&self) -> &dyn RowsHost {
        &*self.ivars().host
    }

    fn workspaces_host(&self) -> &dyn WorkspacesHost {
        &*self.ivars().host
    }

    fn open_host(&self) -> &dyn OpenHost {
        &*self.ivars().host
    }

    fn servers_host(&self) -> &dyn ServersHost {
        &*self.ivars().host
    }

    #[expect(
        clippy::expect_used,
        reason = "the view builds its parts when it is made, before anything calls this"
    )]
    fn ui(&self) -> &Ui {
        self.ivars().ui.get().expect("the panel builds its views in `new`")
    }

    /// The list, for the panel's page.
    pub fn view(&self) -> &NSView {
        &self.ui().scroll
    }

    /// The "+", for the panel's title row.
    pub fn header(&self) -> &NSView {
        &self.ui().header
    }

    /// The row above all others, for the place over the panel's title; none while the host pins none.
    pub fn pinned(&self) -> Option<&NSView> {
        self.ui().pinned.view()
    }

    /// Lists the workspaces of the window anew, the one that shows selected.
    pub fn refresh(&self) {
        self.ui().pinned.show(self.rows_host().pinned());
        let items = rows::items(self.rows_host().rows(), self.rows_host().sections());
        let shown = (items.iter()).position(|item| matches!(item, rows::Item::Row(row) if row.shown));
        let changed = rows::changed(&self.ivars().items.replace(items.clone()), &items);
        let table = &self.ui().table;
        match changed {
            Some(rows) if rows.is_empty() => {}
            Some(rows) => {
                let indexes = NSMutableIndexSet::new();
                for row in rows {
                    indexes.addIndex(row);
                }
                table.reloadDataForRowIndexes_columnIndexes(&indexes, &NSIndexSet::indexSetWithIndex(0));
            }
            None => table.reloadData(),
        }
        if let Some(shown) = shown.filter(|shown| table.selectedRow() != shown.cast_signed()) {
            table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(shown), false);
        } else if shown.is_none() && table.selectedRow() >= 0 {
            // SAFETY: The method takes the sender, here none.
            unsafe { table.deselectAll(None) };
        }
    }

    fn member_at(&self, row: isize) -> Option<Row> {
        match self.ivars().items.borrow().get(usize::try_from(row).ok()?)? {
            rows::Item::Row(row) => Some(row.clone()),
            rows::Item::Heading { .. } => None,
        }
    }

    /// The server of the heading at `row`, `Some(None)` for this Mac's own.
    /// The cell of the item at `row`: a workspace, or a section's heading with "+" where the section takes new ones.
    fn item_cell(&self, row: usize) -> Option<Retained<NSView>> {
        let items = self.ivars().items.borrow();
        match items.get(row)? {
            rows::Item::Row(row) => Some(rows::cell(self.mtm(), row)),
            rows::Item::Heading {
                title,
                detail,
                server,
                why,
                takes_new,
            } => {
                let me: &AnyObject = self.as_ref();
                let plus = server.as_ref().map(|_| {
                    let plus = ide_ui_common::panel::header_button(
                        self.mtm(),
                        "plus",
                        t("Neuer Arbeitsbereich"),
                        Some(me),
                        sel!(ideWorkspaceCreateOn:),
                    );
                    plus.setTag(row.cast_signed());
                    plus.setEnabled(*takes_new);
                    plus
                });
                let cell = rows::heading_cell(self.mtm(), title, detail.as_deref(), plus);
                cell.setToolTip(why.as_deref().map(ns).as_deref());
                Some(cell)
            }
        }
    }

    fn heading_at(&self, row: isize) -> Option<Option<String>> {
        match self.ivars().items.borrow().get(usize::try_from(row).ok()?)? {
            rows::Item::Heading { server, .. } => Some(server.clone()),
            rows::Item::Row(_) => None,
        }
    }

    /// Whether the server of the heading at line `row` takes a new workspace.
    fn takes_new(&self, row: isize) -> bool {
        let items = self.ivars().items.borrow();
        let item = usize::try_from(row).ok().and_then(|row| items.get(row));
        matches!(item, Some(rows::Item::Heading { takes_new: true, .. }))
    }

    /// The place of the workspace at line `row` among the workspaces before it of its own server.
    fn place_of(&self, row: usize) -> usize {
        let items = self.ivars().items.borrow();
        let before = &items[..row.min(items.len())];
        let start = before
            .iter()
            .rposition(|item| matches!(item, rows::Item::Heading { .. }))
            .map_or(0, |at| at + 1);
        before[start..].len()
    }

    /// The workspace a menu item is about while the list still has it, else the one clicked last.
    fn target_of(&self, sender: Option<&AnyObject>) -> Option<Row> {
        match sender.and_then(|sender| sender.downcast_ref::<NSMenuItem>()) {
            Some(item) => {
                let workspace = WorkspaceId::new(menus::subject(item)?.parse().ok()?);
                let row = self.row_with(workspace)?;
                self.member_at(row.cast_signed())
            }
            None => self.member_at(self.ui().table.clickedRow()),
        }
    }

    /// The added server a menu item names or whose heading holds the button pressed.
    fn server_of(&self, sender: Option<&AnyObject>) -> Option<String> {
        let sender = sender?;
        if let Some(button) = sender.downcast_ref::<objc2_app_kit::NSButton>() {
            return self.heading_at(button.tag()).flatten();
        }
        menus::subject(sender.downcast_ref::<NSMenuItem>()?)
    }

    /// The row of `workspace`.
    fn row_with(&self, workspace: WorkspaceId) -> Option<usize> {
        let items = self.ivars().items.borrow();
        (items.iter()).position(|item| matches!(item, rows::Item::Row(row) if row.id == workspace))
    }

    /// Moves `workspace` before row `to`; whether it moved.
    fn move_before(&self, workspace: WorkspaceId, to: usize) -> bool {
        let Some(from) = self.row_with(workspace) else {
            return false;
        };
        let (from, to) = (self.place_of(from), self.place_of(to));
        let index = if from < to { to - 1 } else { to };
        self.workspaces_host().move_to(workspace, index);
        true
    }

    fn act_on_connection(&self, sender: Option<&AnyObject>, action: RemoteAction) {
        if let Some(target) = self.target_of(sender).filter(|target| target.remote.is_some()) {
            self.workspaces_host().connection(target.id, action);
        }
    }

    /// Opens `folder` as the window's workspace, as "Ordner öffnen" does while workspaces are on.
    fn open(&self, folder: PathBuf) {
        self.open_host().open(folder);
    }
}

/// The rows of the panel's list: its sections' headings, which the user neither selects nor drags onto, and their
/// workspaces, which dragging orders.
fn panel_rows() -> TableRows<WorkspacesPanel> {
    TableRows::new(
        |panel: &WorkspacesPanel, _| panel.ivars().items.borrow().len(),
        |panel, _, _, row| panel.item_cell(row),
    )
    .group_rows(|panel, _, row| panel.heading_at(row.cast_signed()).is_some())
    .selectable(|panel, _, row| panel.heading_at(row.cast_signed()).is_none())
    .heights(|panel, table, row| {
        if panel.heading_at(row.cast_signed()).is_some() {
            rows::heading_height()
        } else {
            table.rowHeight()
        }
    })
    .row_views(|panel, _, _| Some(ide_ui_common::panel::WideRow::make(panel.mtm())))
    .drag(
        |panel, _, row| {
            let dragged = panel.member_at(row.cast_signed())?.id;
            let item = NSPasteboardItem::new();
            item.setString_forType(&ns(&dragged.get().to_string()), &ns(ROW_TYPE));
            Some(ProtocolObject::from_retained(item))
        },
        |_, table, _, row, operation| {
            if operation == NSTableViewDropOperation::On {
                table.setDropRow_dropOperation(row, NSTableViewDropOperation::Above);
            }
            NSDragOperation::Move
        },
        |panel, _, info, row| {
            let dragged = info
                .draggingPasteboard()
                .stringForType(&ns(ROW_TYPE))
                .and_then(|text| text.to_string().parse().ok());
            match (dragged, usize::try_from(row)) {
                (Some(workspace), Ok(to)) => panel.move_before(WorkspaceId::new(workspace), to),
                _ => false,
            }
        },
    )
}
