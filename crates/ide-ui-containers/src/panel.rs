//! The Containers panel's view and controller (E136): the tree of Compose projects, containers, images and volumes of
//! the window's Docker context, read again whenever `docker events` reports a change; an empty state without `docker`,
//! a note while the daemon does not run, retried with a growing wait; actions from a context menu and the Containers
//! menu, deleting only after a sheet whose destructive button is never the default.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_docker::board::{Look, Node, Row};
use ide_ui_common::panel::{Fold, HeldReload, KeyedTree, Nesting, PanelFolder, TreeOwner};
use ide_ui_common::registry::WorkspacePart;
use ide_ui_common::ui_size;
use ide_ui_common::workspace_host::{WindowId, Workspace};
use ide_ui_remote::Remote;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSColor, NSMenu, NSMenuDelegate, NSOutlineView, NSPopUpButton, NSStackView, NSStackViewGravity, NSTextField, NSView,
};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use crate::flow::{Event, Flow};
use crate::model::{Listing, Origin, Reach, RowKey, section_title};
use ide_ui_common::util::{guarded, label, ns, set_action};

pub(crate) struct PanelIvars {
    /// The panel's window and folder; the `docker` of a remote workspace runs on its server (E216).
    pub(crate) folder: PanelFolder<Remote>,
    pub(crate) flow: RefCell<Flow>,
    pub(crate) listing: RefCell<Listing>,
    tree: KeyedTree<RowKey>,
    /// The sections and projects the user closed; all others show open.
    closed: RefCell<HashSet<Node>>,
    pub(crate) table: RefCell<Option<Retained<NSOutlineView>>>,
    pub(crate) held: HeldReload,
    note: RefCell<Option<Retained<NSTextField>>>,
    /// The row that keeps the note off the sidebar's edges, hidden while there is no note.
    note_row: RefCell<Option<Retained<NSStackView>>>,
    picker: RefCell<Option<Retained<NSPopUpButton>>>,
    /// The process of `docker events`, with the number of its watch.
    pub(crate) events: Cell<Option<(u64, ide_process::ProcessId)>>,
    /// The PATH the self-test gives in place of the login shell's, to a stand-in `docker` or none.
    #[cfg(feature = "selftest")]
    pub(crate) path: RefCell<Option<String>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `ContainersPanel` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEContainersPanel"]
    #[ivars = PanelIvars]
    /// The Containers panel of one window.
    pub(crate) struct ContainersPanel;

    unsafe impl NSObjectProtocol for ContainersPanel {}

    unsafe impl NSMenuDelegate for ContainersPanel {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            guarded((), || self.fill_menu(menu));
        }
    }

    impl ContainersPanel {
        #[unsafe(method(ideContainersRefresh:))]
        fn refresh_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.tell(Event::Refresh));
        }

        #[unsafe(method(ideContainersContext:))]
        fn context_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let chosen = sender
                    .and_then(|s| s.downcast_ref::<NSPopUpButton>())
                    .and_then(|p| p.titleOfSelectedItem())
                    .map(|t| t.to_string());
                if let Some(chosen) = chosen {
                    self.tell(Event::Chosen(chosen));
                }
            });
        }
    }
);

impl ContainersPanel {
    /// The panel `id` of the window `window` for the folder `root`.
    pub(crate) fn new(
        mtm: MainThreadMarker,
        id: u64,
        window: WindowId,
        root: PathBuf,
        remote: Option<Rc<Remote>>,
    ) -> Retained<ContainersPanel> {
        let this = Self::alloc(mtm).set_ivars(PanelIvars {
            folder: PanelFolder {
                id,
                window,
                root,
                remote,
            },
            flow: RefCell::new(Flow::default()),
            listing: RefCell::new(Listing::default()),
            tree: KeyedTree::default(),
            closed: RefCell::new(HashSet::new()),
            table: RefCell::new(None),
            held: HeldReload::default(),
            note: RefCell::new(None),
            note_row: RefCell::new(None),
            picker: RefCell::new(None),
            events: Cell::new(None),
            #[cfg(feature = "selftest")]
            path: RefCell::new(None),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    pub(crate) fn id(&self) -> u64 {
        self.ivars().folder.id
    }

    pub(crate) fn window(&self) -> WindowId {
        self.ivars().folder.window
    }

    pub(crate) fn root(&self) -> &Path {
        self.ivars().folder.root()
    }

    pub(crate) fn remote(&self) -> Option<&Rc<Remote>> {
        self.ivars().folder.remote()
    }

    pub(crate) fn flow(&self) -> std::cell::Ref<'_, Flow> {
        self.ivars().flow.borrow()
    }

    /// The page and its header.
    pub(crate) fn build(&self) -> (Retained<NSView>, Retained<NSStackView>) {
        let mtm = self.mtm();
        let me: &AnyObject = self.as_ref();
        let picker = NSPopUpButton::new(mtm);
        ide_ui_common::ui_size::follow_control_size(&picker, objc2_app_kit::NSControlSize::Small);
        if let Some(font) = picker.font() {
            ui_size::set_font(&picker, &font);
        }
        set_action(&picker, me, sel!(ideContainersContext:));
        picker.setToolTip(Some(&ns(t("Docker-Kontext dieses Fensters"))));
        ide_ui_common::util::set_label(&picker, Some(t("Docker-Kontext dieses Fensters")));
        let refresh = ide_ui_common::panel::header_button(
            mtm,
            "arrow.clockwise",
            t("Aktualisieren"),
            Some(me),
            sel!(ideContainersRefresh:),
        );
        let header = ide_ui_common::panel::header_of(mtm, &[&picker, &refresh]);
        let (table, scroll) = ide_ui_common::panel::tree_list(self, Nesting::UnderTitle, "containers", t("Container"));
        let note = ide_ui_common::panel::note_line(mtm, ide_ui_common::style::BODY);
        let page = ide_ui_common::panel::panel_page(mtm);
        let note_row = ide_ui_common::panel::padded(mtm, &note);
        page.addView_inGravity(&note_row, NSStackViewGravity::Top);
        page.addView_inGravity(&scroll, NSStackViewGravity::Top);
        self.follow_scrolling(&page);
        *self.ivars().table.borrow_mut() = Some(table);
        *self.ivars().note.borrow_mut() = Some(note);
        *self.ivars().note_row.borrow_mut() = Some(note_row);
        *self.ivars().picker.borrow_mut() = Some(picker);
        (Retained::into_super(page), header)
    }

    #[cfg(not(feature = "selftest"))]
    #[expect(clippy::unused_self, reason = "the self-test's build reads the panel's PATH")]
    pub(crate) fn path(&self) -> Option<String> {
        None
    }

    #[cfg(not(feature = "selftest"))]
    #[expect(clippy::unused_self, reason = "the self-test needs a stand-in docker")]
    pub(crate) fn may_preload(&self) -> bool {
        true
    }

    /// Shows the tree, or the empty state and the note.
    pub(crate) fn show(&self) {
        let flow = self.flow();
        let changed = self.ivars().listing.borrow_mut().show(flow.rows());
        let note = flow.note();
        if let Some(label) = self.ivars().note.borrow().as_ref() {
            label.setStringValue(&ns(&note));
            let reason = match flow.reach() {
                Reach::NotRunning(reason) if !reason.is_empty() => Some(ns(reason)),
                _ => None,
            };
            label.setToolTip(reason.as_deref());
        }
        if let Some(row) = self.ivars().note_row.borrow().as_ref() {
            row.setHidden(note.is_empty());
        }
        if let Some(picker) = self.ivars().picker.borrow().as_ref() {
            picker.removeAllItems();
            for name in flow.contexts() {
                picker.addItemWithTitle(&ns(name));
            }
            picker.selectItemWithTitle(&ns(flow.context().unwrap_or_default()));
            picker.setHidden(flow.contexts().is_empty());
        }
        drop(flow);
        let Some(table) = self.ivars().table.borrow().clone() else {
            return;
        };
        let caught_up = self.ivars().held.catch_up(&table);
        if self.ivars().held.holds(&table) || (!changed && !caught_up) {
            return;
        }
        let tree = &self.ivars().tree;
        let selected = KeyedTree::selected(&table);
        tree.reload(&table);
        self.unfold(&table, None);
        let listing = self.ivars().listing.borrow();
        tree.keep(|key| listing.row(key).is_some());
        drop(listing);
        tree.select(&table, &selected);
    }

    /// The row the menu or the selection is about, with the Docker it was read from.
    pub(crate) fn chosen(&self) -> Option<(Rc<Origin>, Row)> {
        let table = self.ivars().table.borrow().clone()?;
        let key = KeyedTree::<RowKey>::chosen(&table)?;
        let row = self.ivars().listing.borrow().row(&key).cloned()?;
        Some((key.origin, row))
    }
}

impl WorkspacePart for ContainersPanel {
    fn workspace(&self) -> Option<Workspace> {
        self.ivars().folder.workspace()
    }

    fn root(&self) -> &Path {
        ContainersPanel::root(self)
    }
}

impl TreeOwner for ContainersPanel {
    type Key = RowKey;

    fn tree(&self) -> &KeyedTree<RowKey> {
        &self.ivars().tree
    }

    fn with_children<R>(&self, parent: Option<&RowKey>, read: impl FnOnce(&[RowKey]) -> R) -> R {
        read(self.ivars().listing.borrow().children(parent))
    }

    fn cell(&self, key: &RowKey) -> Option<Retained<NSView>> {
        let look = look_of(self.ivars().listing.borrow().row(key)?);
        self.ivars().tree.cell(key, &look, || {
            Some(row_view(self.mtm(), self.ivars().listing.borrow().row(key)?))
        })
    }

    fn fold(&self, key: &RowKey, _place: usize) -> Fold {
        if self.ivars().closed.borrow().contains(&key.node) {
            Fold::Kept
        } else {
            Fold::Open
        }
    }

    fn user_toggled(&self, key: RowKey, open: bool) {
        let mut closed = self.ivars().closed.borrow_mut();
        if open {
            closed.remove(&key.node);
        } else {
            closed.insert(key.node);
        }
    }
}

/// A hash of what the cell of `row` shows.
fn look_of(row: &Row) -> u64 {
    let mut hasher = DefaultHasher::new();
    (row.level, &row.label, &row.detail, std::mem::discriminant(&row.look)).hash(&mut hasher);
    hasher.finish()
}

/// The symbol, its description and colour for a row; the shapes differ, so the state reads without colour (E101).
fn look_symbol(row: &Row) -> (&'static str, String, Retained<NSColor>) {
    match (&row.node, row.look) {
        (Node::Section(_), _) => ("", String::new(), NSColor::secondaryLabelColor()),
        (Node::Image(_), _) => (
            "square.stack.3d.up",
            t("Docker-Image").to_string(),
            NSColor::secondaryLabelColor(),
        ),
        (Node::Volume(_), _) => (
            "externaldrive",
            t("Docker-Volume").to_string(),
            NSColor::secondaryLabelColor(),
        ),
        (_, Look::Running) => ("play.circle.fill", t("Läuft").to_string(), NSColor::systemGreenColor()),
        (_, Look::Partly) => (
            "circle.lefthalf.filled",
            t("Teilweise").to_string(),
            NSColor::systemOrangeColor(),
        ),
        (_, Look::Stopped | Look::Plain) => ("stop.circle", t("Gestoppt").to_string(), NSColor::secondaryLabelColor()),
    }
}

fn row_view(mtm: MainThreadMarker, row: &Row) -> Retained<NSView> {
    if let Node::Section(section) = &row.node {
        return ide_ui_common::panel::section_cell(mtm, section_title(*section)).into_super();
    }
    let (name, description, color) = look_symbol(row);
    let spoken = if description.is_empty() {
        format!("{}, {}", row.label, row.detail)
    } else {
        format!("{}, {description}, {}", row.label, row.detail)
    };
    let (stack, text) = ide_ui_common::panel::icon_row(mtm, (name, &description, &color), &row.label, 0, &spoken);
    text.setContentCompressionResistancePriority_forOrientation(
        objc2_app_kit::NSLayoutPriorityDefaultLow,
        objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
    );
    let detail = label(mtm, &row.detail);
    detail.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
    detail.setContentCompressionResistancePriority_forOrientation(
        objc2_app_kit::NSLayoutPriorityDefaultLow - 1.0,
        objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
    );
    detail.setTextColor(Some(&NSColor::secondaryLabelColor()));
    ui_size::set_system_font(&detail, ide_ui_common::style::SMALL);
    stack.addView_inGravity(&detail, NSStackViewGravity::Trailing);
    stack.into_super()
}

#[cfg(feature = "selftest")]
mod selftest_probe;
