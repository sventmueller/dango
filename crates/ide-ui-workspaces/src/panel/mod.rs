//! The workspaces panel among a folder window's panels: the workspaces that share the window's place, with the one
//! that shows selected; a click shows another, dragging orders them, the context menu renames, reveals, copies the
//! path and removes, and "+" in the title row adds a folder or a remote workspace, whose row's menu opens, closes and
//! edits its connection.

mod host;
mod menus;
mod rows;
#[cfg(feature = "selftest")]
mod selftest_probe;

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use ide_ui_common::util::{guarded, ns, set_action};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControlTextEditingDelegate, NSDragOperation, NSDraggingInfo, NSMenu, NSMenuDelegate, NSPasteboardItem,
    NSPasteboardWriting, NSScrollView, NSStackView, NSTableView, NSTableViewDataSource, NSTableViewDelegate,
    NSTableViewDropOperation, NSView,
};
use objc2_foundation::{NSArray, NSIndexSet, NSObjectProtocol, NSString};
use splat_i18n::t;

pub use host::{Host, RemoteAction};
pub use menus::choose_folder;
pub use rows::{Row, Status};

/// The type a dragged row carries, its index, which only this list reads.
const ROW_TYPE: &str = "ide.workspace.row";

/// What a workspaces panel holds.
pub struct Ivars {
    /// The window whose sidebar holds the panel.
    host: Rc<dyn Host>,
    ui: OnceCell<Ui>,
    rows: RefCell<Vec<Row>>,
    /// The branch of each folder as it was read last.
    branches: RefCell<HashMap<PathBuf, Option<String>>>,
}

struct Ui {
    scroll: Retained<NSScrollView>,
    table: Retained<NSTableView>,
    header: Retained<NSStackView>,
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

    unsafe impl NSControlTextEditingDelegate for WorkspacesPanel {}

    unsafe impl NSTableViewDataSource for WorkspacesPanel {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn row_count(&self, _table: &NSTableView) -> isize {
            guarded(0, || isize::try_from(self.ivars().rows.borrow().len()).unwrap_or(0))
        }

        #[unsafe(method_id(tableView:pasteboardWriterForRow:))]
        fn writer(&self, _table: &NSTableView, row: isize) -> Option<Retained<ProtocolObject<dyn NSPasteboardWriting>>> {
            guarded(None, || {
                let item = NSPasteboardItem::new();
                item.setString_forType(&ns(&row.to_string()), &ns(ROW_TYPE));
                Some(ProtocolObject::from_retained(item))
            })
        }

        #[unsafe(method(tableView:validateDrop:proposedRow:proposedDropOperation:))]
        fn validate_drop(
            &self,
            table: &NSTableView,
            _info: &ProtocolObject<dyn NSDraggingInfo>,
            row: isize,
            operation: NSTableViewDropOperation,
        ) -> NSDragOperation {
            guarded(NSDragOperation::None, || {
                if operation == NSTableViewDropOperation::On {
                    table.setDropRow_dropOperation(row, NSTableViewDropOperation::Above);
                }
                NSDragOperation::Move
            })
        }

        #[unsafe(method(tableView:acceptDrop:row:dropOperation:))]
        fn accept_drop(
            &self,
            _table: &NSTableView,
            info: &ProtocolObject<dyn NSDraggingInfo>,
            row: isize,
            _operation: NSTableViewDropOperation,
        ) -> bool {
            guarded(false, || {
                let dragged = info
                    .draggingPasteboard()
                    .stringForType(&ns(ROW_TYPE))
                    .and_then(|text| text.to_string().parse::<usize>().ok());
                match (dragged, usize::try_from(row)) {
                    (Some(from), Ok(to)) => self.move_row(from, to),
                    _ => false,
                }
            })
        }
    }

    unsafe impl NSTableViewDelegate for WorkspacesPanel {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for(
            &self,
            _table: &NSTableView,
            _column: Option<&objc2_app_kit::NSTableColumn>,
            row: isize,
        ) -> Option<Retained<NSView>> {
            guarded(None, || {
                let rows = self.ivars().rows.borrow();
                let row = rows.get(usize::try_from(row).ok()?)?;
                Some(rows::cell(self.mtm(), row, self.branch(row)))
            })
        }

        #[unsafe(method_id(tableView:rowViewForRow:))]
        fn row_view(&self, _table: &NSTableView, _row: isize) -> Option<Retained<objc2_app_kit::NSTableRowView>> {
            Some(crate::row_view::QuietRow::make(self.mtm()))
        }
    }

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
                    self.host().show(target.id);
                }
            });
        }

        #[unsafe(method(ideWorkspaceRename:))]
        fn rename_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(target) = self.member_at(self.row_of(sender)) {
                    menus::rename(self, &target);
                }
            });
        }

        #[unsafe(method(ideWorkspaceReveal:))]
        fn reveal_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(folder) = self.member_at(self.row_of(sender)).and_then(|target| target.folder) {
                    menus::reveal(&folder);
                }
            });
        }

        #[unsafe(method(ideWorkspaceCopyPath:))]
        fn copy_path_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(folder) = self.member_at(self.row_of(sender)).and_then(|target| target.folder) {
                    menus::copy_text(&folder.to_string_lossy());
                }
            });
        }

        #[unsafe(method(ideWorkspaceRemove:))]
        fn remove_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(target) = self.member_at(self.row_of(sender)) {
                    self.host().remove(target.id);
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
                let item = sender.and_then(|s| s.downcast_ref::<objc2_app_kit::NSMenuItem>());
                let path = item.and_then(|item| item.representedObject()?.downcast::<NSString>().ok());
                if let Some(path) = path {
                    self.open(PathBuf::from(path.to_string()));
                }
            });
        }

        #[unsafe(method(ideWorkspaceRemote:))]
        fn remote_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.host().open_remote());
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
    /// The panel of `owner`'s window, with its list and the "+" of its title row.
    pub fn new(mtm: MainThreadMarker, host: Rc<dyn Host>) -> Retained<WorkspacesPanel> {
        let ivars = Ivars {
            host,
            ui: OnceCell::new(),
            rows: RefCell::default(),
            branches: RefCell::default(),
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
        rows::follow_row_height(&table);
        // SAFETY: The table holds its data source and delegate weakly; the window's sidebar keeps the panel alive.
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        set_action(&table, self, sel!(ideWorkspaceClicked:));
        // SAFETY: The panel answers the double action with a method that takes the sender; `set_action` checked it.
        unsafe { table.setDoubleAction(Some(sel!(ideWorkspaceRename:))) };
        table.registerForDraggedTypes(&NSArray::from_retained_slice(&[ns(ROW_TYPE)]));
        table.setDraggingSourceOperationMask_forLocal(NSDragOperation::Move, true);
        let menu = NSMenu::new(mtm);
        menu.setDelegate(Some(ProtocolObject::from_ref(self)));
        // SAFETY: The table keeps the menu; its delegate, the panel, outlives the table with the window's sidebar.
        unsafe { table.setMenu(Some(&menu)) };
        let header = ide_ui_common::panel::header_row(mtm);
        let me: &AnyObject = self.as_ref();
        header.addArrangedSubview(&ide_ui_common::panel::header_button(
            mtm,
            "plus",
            t("Neuer Arbeitsbereich"),
            Some(me),
            sel!(ideWorkspacesPlus:),
        ));
        Ui { scroll, table, header }
    }

    fn host(&self) -> &dyn Host {
        &*self.ivars().host
    }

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

    /// Lists the workspaces of the window anew, the one that shows selected, and reads the branches of their folders.
    pub fn refresh(&self) {
        let rows = self.host().rows();
        let folders: Vec<PathBuf> = rows.iter().filter_map(|row| row.folder.clone()).collect();
        let shown = rows.iter().position(|row| row.shown);
        *self.ivars().rows.borrow_mut() = rows;
        let table = &self.ui().table;
        table.reloadData();
        if let Some(shown) = shown {
            table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(shown), false);
        }
        self.read_branches(folders);
    }

    /// Reads the branch of each of `folders` on the disk lane, and shows them once read.
    fn read_branches(&self, folders: Vec<PathBuf>) {
        if folders.is_empty() {
            return;
        }
        let panel = dispatch2::MainThreadBound::new(Weak::from(self), self.mtm());
        let read = ide_core::lane::DISK.try_run(move || {
            let branches: Vec<(PathBuf, Option<String>)> = folders
                .into_iter()
                .map(|folder| {
                    let branch = ide_workspaces::windows::branch_of(&folder);
                    (folder, branch)
                })
                .collect();
            ide_ui_common::util::main_soon(move || {
                if let Some(mtm) = MainThreadMarker::new()
                    && let Some(panel) = panel.get(mtm).load()
                {
                    panel.branches_read(branches);
                }
            });
        });
        if read.is_err() {
            ide_core::diag::report("reading the branches of the workspaces", "the disk lane is full");
        }
    }

    fn branches_read(&self, read: Vec<(PathBuf, Option<String>)>) {
        let changed = {
            let mut branches = self.ivars().branches.borrow_mut();
            let mut changed = false;
            for (folder, branch) in read {
                changed |= branches.get(&folder) != Some(&branch);
                branches.insert(folder, branch);
            }
            changed
        };
        if changed {
            let table = &self.ui().table;
            let selected = table.selectedRowIndexes();
            table.reloadData();
            table.selectRowIndexes_byExtendingSelection(&selected, false);
        }
    }

    fn branch(&self, row: &Row) -> Option<String> {
        let folder = row.folder.as_ref()?;
        self.ivars().branches.borrow().get(folder).cloned().flatten()
    }

    /// The workspace in row `row`.
    fn member_at(&self, row: isize) -> Option<Row> {
        self.ivars().rows.borrow().get(usize::try_from(row).ok()?).cloned()
    }

    /// The row a menu item acts on, its tag, else the row clicked last.
    fn row_of(&self, sender: Option<&AnyObject>) -> isize {
        sender
            .and_then(|sender| sender.downcast_ref::<objc2_app_kit::NSMenuItem>())
            .map_or_else(|| self.ui().table.clickedRow(), objc2_app_kit::NSMenuItem::tag)
    }

    /// Moves the workspace of row `from` before row `to`; whether it moved.
    fn move_row(&self, from: usize, to: usize) -> bool {
        let Some(target) = self.member_at(isize::try_from(from).unwrap_or(-1)) else {
            return false;
        };
        let index = if from < to { to - 1 } else { to };
        self.host().move_to(target.id, index);
        true
    }

    /// Does `action` to the connection of the remote workspace of the row a menu item acts on.
    fn act_on_connection(&self, sender: Option<&AnyObject>, action: RemoteAction) {
        if let Some(target) = self
            .member_at(self.row_of(sender))
            .filter(|target| target.remote.is_some())
        {
            self.host().connection(target.id, action);
        }
    }

    /// Opens `folder` as the window's workspace, as "Ordner öffnen" does while workspaces are on.
    fn open(&self, folder: PathBuf) {
        self.host().open(folder);
    }
}
