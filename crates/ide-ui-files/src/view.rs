//! The view of the files panel: the owner of the outline view's rows, which draws them and passes clicks, folds and
//! menu commands on to the controller.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ide_project::Entry;
use ide_project::files_panel::{Command, Kind, Live, Model, Row};
use ide_ui_common::back::{Back, Home};
use ide_ui_common::panel::{Fold, KeyedTree, Toggled, TreeOwner};
use ide_ui_common::registry::{Registry, WorkspacePart};
use ide_ui_common::util::{Observation, activate, after_tracking, auto_layout, guarded, label, ns};
use ide_ui_common::workspace_host::{Workspace, WorkspaceId};
use ide_ui_common::{build, paint, ui_size};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSControlSize, NSImageAlignment, NSImageView, NSLayoutAttribute, NSLineBreakMode, NSMenu,
    NSMenuDelegate, NSOutlineView, NSTableCellView, NSUserInterfaceItemIdentification, NSUserInterfaceLayoutDirection,
    NSView,
};
use objc2_foundation::{NSIndexSet, NSObjectProtocol, NSRange};

use crate::folder::Folder;
use crate::hover::TreeHover;
use crate::line::Line;

/// The file lists of the open workspaces.
#[derive(Default)]
pub struct State {
    pub(crate) home: Home<State>,
    pub(crate) panels: Registry<Retained<FileTreeSource>>,
    /// The workspaces whose folder a worker still opens, each with the id its list gets.
    pub(crate) opening: RefCell<HashMap<WorkspaceId, u64>>,
    pub(crate) patience: Option<Duration>,
}

impl State {
    /// A state whose lists wait `patience` for the disk to open their folder before their place shows without them.
    pub fn with_patience(patience: Duration) -> State {
        State {
            patience: Some(patience),
            ..State::default()
        }
    }
}

pub(crate) struct TreeIvars {
    /// The way back to the list, which readings from other threads carry.
    pub(crate) way: Way,
    /// The workspace whose folder the list shows.
    pub(crate) workspace: WorkspaceId,
    pub(crate) folder: Rc<Folder>,
    /// The page with the tree, which keeps the outline view.
    pub(crate) page: Retained<NSView>,
    /// The outline view the source feeds, which holds the source only weakly.
    outline: Weak<NSOutlineView>,
    /// The buttons of the panel's title row, once asked for.
    pub(crate) buttons: RefCell<Option<Retained<NSView>>>,
    /// Fills the rows again when the user chose other file icons.
    _icons: Observation,
    /// The pointer's reads ahead over the tree.
    _hover: Retained<TreeHover>,
    pub(crate) model: RefCell<Model>,
    pub(crate) tree: KeyedTree<Line>,
    /// The entries of each open folder as the outline view was last told them.
    shown: RefCell<HashMap<PathBuf, Listed>>,
    /// The folders opened whose entries are still being read.
    pub(crate) pending: RefCell<HashMap<PathBuf, Pending>>,
    /// Folders that closed whose rows the outline view still holds until it reads them anew.
    pub(crate) closing: RefCell<Vec<PathBuf>>,
    /// The folders rows inside of which may have left the outline view since the items of rows it no longer holds
    /// were let go of.
    pub(crate) stale: RefCell<Vec<PathBuf>>,
}

/// The way back to the list `id`, while it is open.
#[derive(Clone)]
pub(crate) struct Way {
    pub(crate) lists: Back<State>,
    pub(crate) id: u64,
}

impl Way {
    pub(crate) fn with(&self, f: impl FnOnce(&FileTreeSource)) {
        self.lists.with(|lists| lists.panels.with(self.id, f));
    }
}

/// The entries of an open folder, with the rows that stand for them.
struct Listed {
    entries: Arc<[Entry]>,
    lines: Vec<Line>,
}

/// A folder that opened before its entries were read.
#[derive(Default)]
pub(crate) struct Pending {
    /// Reading takes long enough for the folder to show a spinner.
    pub(crate) spinning: bool,
    /// The folders inside open as well, as Option asks.
    pub(crate) deep: bool,
}

/// The identifier of the rows the outline view keeps for reuse.
const ROW: &str = "file";

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `FileTreeSource` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEFileTreeSource"]
    #[ivars = TreeIvars]
    pub(crate) struct FileTreeSource;

    unsafe impl NSObjectProtocol for FileTreeSource {}

    unsafe impl NSMenuDelegate for FileTreeSource {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            guarded((), || self.fill_menu(menu));
        }
    }

    impl FileTreeSource {
        #[unsafe(method(ideRowClicked:))]
        fn row_clicked_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(view) = sender.and_then(|s| s.downcast_ref::<NSOutlineView>()) else { return };
                let row = view.clickedRow();
                if !self.opens_in_pane(view, row) && !extends_selection(self.mtm()) {
                    let (source, view) = (self.retain(), view.retain());
                    // A file opened while AppKit still tracks the click brings another window tab forward under it.
                    after_tracking(move || source.row_clicked(&view, row));
                }
            });
        }

        #[unsafe(method(ideRowDoubleClicked:))]
        fn row_double_clicked_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(view) = sender.and_then(|s| s.downcast_ref::<NSOutlineView>()) else { return };
                self.row_double_clicked(view, view.clickedRow());
            });
        }

        #[unsafe(method(ideOpenBesideClicked:))]
        fn open_beside(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.command(Command::OpenBeside));
        }

        #[unsafe(method(ideOpenBelowClicked:))]
        fn open_below(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.command(Command::OpenBelow));
        }

        #[unsafe(method(ideOpenInPaneChosen:))]
        fn open_in_pane_chosen(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                self.open_in_chosen_pane(build::tag_of(sender));
            });
        }

        #[unsafe(method(ideOpenAsPreview:))]
        fn open_as_preview(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.command(Command::OpenAsPreview));
        }

        #[unsafe(method(ideOpenInBrowserTab:))]
        fn open_in_browser_tab(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.command(Command::OpenInBrowserTab));
        }

        #[unsafe(method(ideRevealInFinder:))]
        fn reveal(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.command(Command::Reveal));
        }

        #[unsafe(method(ideCopyPath:))]
        fn copy_path(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.command(Command::CopyPath));
        }

        #[unsafe(method(ideCopyRelativePath:))]
        fn copy_relative_path(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.command(Command::CopyRelativePath));
        }

        #[unsafe(method(ideShowFileHistory:))]
        fn show_file_history(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.command(Command::FileHistory));
        }

        #[unsafe(method(ideMoveToTrash:))]
        fn move_to_trash(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.command(Command::Trash));
        }

        #[unsafe(method(ideDelete:))]
        fn delete(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.command(Command::Delete));
        }

        #[unsafe(method(ideNewFile:))]
        fn new_file(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.command(Command::NewFile));
        }

        #[unsafe(method(ideNewFolder:))]
        fn new_folder(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.command(Command::NewFolder));
        }

        #[unsafe(method(ideRename:))]
        fn rename(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.command(Command::Rename));
        }

        #[unsafe(method(ideTreeNewFile:))]
        fn header_new_file(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.create_from_header(Kind::File));
        }

        #[unsafe(method(ideTreeNewFolder:))]
        fn header_new_folder(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.create_from_header(Kind::Folder));
        }

        #[unsafe(method(ideTreeCollapseAll:))]
        fn collapse_all(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(view) = self.outline() {
                    // SAFETY: Nil stands for the root, whose items and their children all fold.
                    unsafe { view.collapseItem_collapseChildren(None, true) };
                }
            });
        }
    }
);

impl FileTreeSource {
    pub(crate) fn new(
        mtm: MainThreadMarker,
        way: Way,
        workspace: WorkspaceId,
        folder: Rc<Folder>,
        page: Retained<NSView>,
        outline: Weak<NSOutlineView>,
        hover: Retained<TreeHover>,
    ) -> Retained<Self> {
        let rows = outline.clone();
        let icons = ide_ui_icons::on_change(mtm, move || {
            if let Some(view) = rows.load() {
                let all = NSRange::new(0, usize::try_from(view.numberOfRows()).unwrap_or(0));
                view.reloadDataForRowIndexes_columnIndexes(
                    &NSIndexSet::indexSetWithIndexesInRange(all),
                    &NSIndexSet::indexSetWithIndex(0),
                );
            }
        });
        let ivars = TreeIvars {
            way,
            workspace,
            model: RefCell::new(Model::new(folder.root().to_path_buf())),
            folder,
            page,
            outline,
            buttons: RefCell::new(None),
            _icons: icons,
            _hover: hover,
            tree: KeyedTree::default(),
            shown: RefCell::new(HashMap::new()),
            pending: RefCell::new(HashMap::new()),
            closing: RefCell::new(Vec::new()),
            stale: RefCell::new(Vec::new()),
        };
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(FileTreeSource::alloc(mtm).set_ivars(ivars)), init] }
    }

    /// The outline view the source feeds, while it lives.
    pub(crate) fn outline(&self) -> Option<Retained<NSOutlineView>> {
        self.ivars().outline.load()
    }

    /// The entries of the open folder `dir` as the outline view was last told them.
    pub(crate) fn entries_of(&self, dir: &Path) -> Option<Arc<[Entry]>> {
        self.ivars()
            .shown
            .borrow()
            .get(dir)
            .map(|listed| listed.entries.clone())
    }

    /// Has the rows of the open folder `dir` be `entries` from now on.
    pub(crate) fn show_entries(&self, dir: &Path, entries: Arc<[Entry]>) {
        let ivars = self.ivars();
        {
            let mut model = ivars.model.borrow_mut();
            for entry in entries.iter() {
                model.note(&entry.path, Row::of(entry));
            }
        }
        let lines = entries.iter().map(|entry| Line::Entry(entry.path.clone())).collect();
        ivars
            .shown
            .borrow_mut()
            .insert(dir.to_path_buf(), Listed { entries, lines });
    }

    /// Forgets the entries of the folders for which `gone` holds.
    pub(crate) fn hide_entries(&self, gone: impl Fn(&Path) -> bool) {
        self.ivars().shown.borrow_mut().retain(|dir, _| !gone(dir));
    }

    /// Lets go of the items and rows inside `dir` of paths the outline view no longer holds.
    pub(crate) fn forget_inside(&self, dir: &Path) {
        let ivars = self.ivars();
        let (shown, pending, closing) = (ivars.shown.borrow(), ivars.pending.borrow(), ivars.closing.borrow());
        let unsettled = pending.keys().chain(closing.iter()).map(PathBuf::as_path);
        let folders = shown
            .iter()
            .map(|(folder, listed)| (folder.as_path(), &listed.entries[..]));
        let live = Live::within(dir, folders, unsettled);
        ivars.tree.keep(|line| match line {
            Line::Entry(path) => live.contains(path),
            Line::Reading(folder) => pending.get(folder).is_some_and(|waiting| waiting.spinning),
        });
        ivars.model.borrow_mut().keep_rows(&live);
    }

    /// Follows the row of the folder `path` as it opened, with the folders inside when `deep`, or closed.
    fn folder_toggled(&self, line: &Line, open: bool, deep: bool) {
        let Line::Entry(path) = line else { return };
        if open {
            self.folder_opens(path, deep);
        } else {
            self.folder_closed(path);
        }
        self.turn_chevron(path, open);
    }

    /// Points the chevron of the folder `path` that opened or closed down or the way the interface reads.
    fn turn_chevron(&self, path: &Path, open: bool) {
        let Some(view) = self.outline() else { return };
        let row = self.ivars().tree.row_of(&view, &Line::Entry(path.to_path_buf()));
        let cell = row
            .and_then(|row| view.viewAtColumn_row_makeIfNecessary(0, row.cast_signed(), false))
            .and_then(|cell| cell.downcast::<NSTableCellView>().ok());
        let Some(cell) = cell else { return };
        // SAFETY: The cell is one this tree made, whose image view is the icon it set.
        if let Some(image) = unsafe { cell.imageView() } {
            image.setImage(ide_ui_common::file_outline::chevron(open).as_deref());
        }
        fill_set_icon(&cell, path, Some(open));
    }
}

impl TreeOwner for FileTreeSource {
    type Key = Line;

    fn tree(&self) -> &KeyedTree<Line> {
        &self.ivars().tree
    }

    fn with_children<R>(&self, parent: Option<&Line>, read: impl FnOnce(&[Line]) -> R) -> R {
        let ivars = self.ivars();
        let dir = match parent {
            None => ivars.folder.root(),
            Some(Line::Entry(path)) => path,
            Some(Line::Reading(_)) => return read(&[]),
        };
        if let Some(listed) = ivars.shown.borrow().get(dir) {
            return read(&listed.lines);
        }
        if ivars.pending.borrow().get(dir).is_some_and(|waiting| waiting.spinning) {
            return read(&[Line::Reading(dir.to_path_buf())]);
        }
        read(&[])
    }

    /// A folder opens before its entries are read.
    fn expandable(&self, line: &Line) -> bool {
        let Line::Entry(path) = line else { return false };
        self.ivars().model.borrow().row(path).is_some_and(|row| row.expandable)
    }

    fn cell(&self, line: &Line) -> Option<Retained<NSView>> {
        let mtm = self.mtm();
        let Line::Entry(path) = line else {
            return Some(spinner_view(mtm));
        };
        let view = self.outline()?;
        let row = self.ivars().model.borrow().row(path).unwrap_or_default();
        let open = row.expandable.then(|| self.ivars().tree.is_open(&view, line));
        // SAFETY: The identifier names cells `row_view` made; no owner is involved.
        let reused = unsafe { view.makeViewWithIdentifier_owner(&ns(ROW), None) };
        let cell = reused.and_then(|cell| cell.downcast::<NSTableCellView>().ok());
        let cell = cell.unwrap_or_else(|| row_view(mtm));
        fill_row(&cell, path, row.ignored, open);
        Some(cell.into_super())
    }

    fn fold(&self, _line: &Line, _place: usize) -> Fold {
        Fold::Kept
    }

    fn user_toggled(&self, line: Line, open: bool) {
        self.folder_toggled(&line, open, option_held(self.mtm()));
    }

    /// The tree itself opens the folders inside one that opened with all its folders.
    fn toggled(&self, toggled: Toggled<Line>) {
        if toggled.by_user {
            self.user_toggled(toggled.key, toggled.open);
        } else {
            self.folder_toggled(&toggled.key, toggled.open, true);
        }
    }
}

/// Whether the click that is being handled adds to the selection, with Shift or Command, rather than opening a file.
fn extends_selection(mtm: MainThreadMarker) -> bool {
    let event = NSApplication::sharedApplication(mtm).currentEvent();
    event.is_some_and(|event| adds_to_selection(event.modifierFlags()))
}

/// Whether a click with `flags` held adds to the selection.
fn adds_to_selection(flags: objc2_app_kit::NSEventModifierFlags) -> bool {
    flags.intersects(objc2_app_kit::NSEventModifierFlags::Shift | objc2_app_kit::NSEventModifierFlags::Command)
}

/// The path of the entry at `row` of `view`; none for a spinner or no row.
pub(crate) fn path_at(view: &NSOutlineView, row: isize) -> Option<PathBuf> {
    KeyedTree::<Line>::key_at(view, row)?.entry()
}

/// Whether the event being handled holds Option, which opens a folder with all the folders inside.
fn option_held(mtm: MainThreadMarker) -> bool {
    let event = NSApplication::sharedApplication(mtm).currentEvent();
    event.is_some_and(|event| {
        event
            .modifierFlags()
            .contains(objc2_app_kit::NSEventModifierFlags::Option)
    })
}

/// The row of a folder whose entries take a while to read.
fn spinner_view(mtm: MainThreadMarker) -> Retained<NSView> {
    let cell = NSTableCellView::new(mtm);
    let spinner = build::spinner(mtm, NSControlSize::Small);
    cell.addSubview(&spinner);
    activate([
        spinner.leadingAnchor().constraintEqualToAnchor(&cell.leadingAnchor()),
        spinner.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
    ]);
    build::spin(&spinner, true);
    cell.into_super()
}

/// Shows `path` in `cell`: its icon, or the chevron of a folder that is `open` or not, and its name.
fn fill_row(cell: &NSTableCellView, path: &Path, ignored: bool, open: Option<bool>) {
    let mtm = cell.mtm();
    // SAFETY: The cell is one `row_view` made, whose image view and text field it set.
    let (Some(image), Some(label)) = (unsafe { cell.imageView() }, unsafe { cell.textField() }) else {
        return;
    };
    if let Some(open) = open {
        ide_ui_icons::clear(&image);
        image.setImage(ide_ui_common::file_outline::chevron(open).as_deref());
        // At the start of the icon's place, where the search panel's chevrons sit under the panel's title.
        let rtl = NSApplication::sharedApplication(mtm).userInterfaceLayoutDirection()
            == NSUserInterfaceLayoutDirection::RightToLeft;
        image.setImageAlignment(if rtl {
            NSImageAlignment::AlignRight
        } else {
            NSImageAlignment::AlignLeft
        });
    } else if ide_ui_icons::has_pack() {
        ide_ui_icons::clear(&image);
    } else {
        ide_ui_icons::show_scaled(&image, path, false, ui_size::scaled(1.0));
        image.setImageAlignment(NSImageAlignment::AlignCenter);
    }
    fill_set_icon(cell, path, open);
    label.setStringValue(&ns(&row_name(path)));
    label.setTextColor(Some(&*if ignored { paint::text_faint() } else { paint::text() }));
    cell.setToolTip(Some(&ns(&path.to_string_lossy())));
}

/// Shows the icon of the user's own set beside the triangle's place, which a folder needs for its triangle; without a set
/// the place is as good as gone.
fn fill_set_icon(cell: &NSTableCellView, path: &Path, open: Option<bool>) {
    let Some(icon) = cell
        .viewWithTag(SET_ICON)
        .and_then(|view| view.downcast::<NSImageView>().ok())
    else {
        return;
    };
    let has_set = ide_ui_icons::has_pack();
    for constraint in &icon.constraints() {
        if constraint.firstAttribute() == NSLayoutAttribute::Width {
            constraint.setConstant(if has_set { ui_size::scaled(ICON_SIDE) } else { 0.0 });
        }
    }
    match open {
        _ if !has_set => ide_ui_icons::clear(&icon),
        Some(open) => {
            if !ide_ui_icons::show_folder(&icon, path, open, ui_size::scaled(1.0)) {
                ide_ui_icons::clear(&icon);
            }
        }
        None => ide_ui_icons::show_scaled(&icon, path, false, ui_size::scaled(1.0)),
    }
}

fn row_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// The side of a row's icon at the default interface size.
const ICON_SIDE: f64 = 16.0;
/// The room between a row's icon and its name at the default interface size.
const ICON_GAP: f64 = 5.0;

/// The tag of the view with the icon of the user's own set.
const SET_ICON: isize = 1;

/// An empty row for `fill_row`, which the outline view keeps for reuse.
fn row_view(mtm: MainThreadMarker) -> Retained<NSTableCellView> {
    let cell = NSTableCellView::new(mtm);
    cell.setIdentifier(Some(&ns(ROW)));
    let image: Retained<NSImageView> = ide_ui_icons::image_view(mtm, Path::new(""), true);
    let set_icon = NSImageView::new(mtm);
    set_icon.setTag(SET_ICON);
    ide_ui_common::util::hide_from_voiceover(&set_icon);
    let label = label(mtm, "");
    ui_size::set_system_font(&label, ide_ui_common::style::BODY);
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    cell.addSubview(&image);
    cell.addSubview(&set_icon);
    cell.addSubview(&label);
    // SAFETY: Both views are subviews of the cell, which keeps them.
    unsafe {
        cell.setImageView(Some(&image));
        cell.setTextField(Some(&label));
    }
    auto_layout(&[&image, &set_icon, &label]);
    let (width, height) = (
        image.widthAnchor().constraintEqualToConstant(ICON_SIDE),
        image.heightAnchor().constraintEqualToConstant(ICON_SIDE),
    );
    let gap = label
        .leadingAnchor()
        .constraintEqualToAnchor_constant(&set_icon.trailingAnchor(), ICON_GAP);
    ui_size::follow_length(&width, ICON_SIDE);
    ui_size::follow_length(&height, ICON_SIDE);
    ui_size::follow_length(&gap, ICON_GAP);
    activate([
        image.leadingAnchor().constraintEqualToAnchor(&cell.leadingAnchor()),
        image.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        width,
        height,
        set_icon
            .leadingAnchor()
            .constraintEqualToAnchor(&image.trailingAnchor()),
        set_icon.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        set_icon.widthAnchor().constraintEqualToConstant(0.0),
        set_icon.heightAnchor().constraintEqualToAnchor(&image.heightAnchor()),
        gap,
        label
            .trailingAnchor()
            .constraintLessThanOrEqualToAnchor(&cell.trailingAnchor()),
        label.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
    ]);
    cell
}

impl WorkspacePart for FileTreeSource {
    fn workspace(&self) -> Option<Workspace> {
        Workspace::open(self.ivars().workspace)
    }

    fn root(&self) -> &Path {
        self.ivars().folder.root()
    }
}

#[cfg(test)]
mod tests;

#[cfg(feature = "selftest")]
mod selftest_probe;
