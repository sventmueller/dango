//! The branch in the window's toolbar: a pull-down with what the Git panel's branch popup offers, with a new
//! worktree where the app offers one, hidden where git does not run.

use objc2::rc::{Retained, Weak};
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSBezelStyle, NSMenu, NSMenuDelegate, NSMenuItem, NSPopUpButton, NSToolbarItem};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use super::model::Phase;
use super::panel::GitPanel;
use ide_ui_common::util::{guarded, ns, symbol};
use ide_ui_common::workspace_host::{AsWorkspace, Workspace};

pub(super) struct Shown {
    item: Weak<NSToolbarItem>,
    popup: Weak<NSPopUpButton>,
    controller: Workspace,
    /// What fills the pull-down's branches as it opens, which the menu holds weakly.
    _menu: Retained<BranchMenu>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `BranchMenu` does not implement Drop.
    /// The delegate of a toolbar's branch pull-down: lists the branches of its workspace's panel as it opens.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEGitBranchMenu"]
    #[ivars = (Workspace, std::rc::Weak<crate::State>)]
    pub(super) struct BranchMenu;

    unsafe impl NSObjectProtocol for BranchMenu {}

    unsafe impl NSMenuDelegate for BranchMenu {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            guarded((), || {
                let (controller, shared) = self.ivars();
                if let Some(shared) = shared.upgrade() {
                    fill(&shared, *controller, menu);
                }
            });
        }
    }
);

/// The width of the branch's button in points; longer names are cut short.
const BRANCH_WIDTH: f64 = 160.0;

/// The toolbar item of `controller`'s window, filled from the workspace's Git panel once that read the repository; a
/// panel that reads on demand reads it for the item if nothing else asked for it yet, without building its views.
pub fn toolbar_item(controller: &(impl AsWorkspace + ?Sized)) -> Retained<NSToolbarItem> {
    let controller = &controller.as_workspace();
    let mtm = controller.mtm();
    let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), &ns(crate::host::style().toolbar_id));
    let popup = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(120.0, 24.0)),
        true,
    );
    popup.setBezelStyle(NSBezelStyle::Toolbar);
    // A width of its own, as each change of the item's width lays out the whole toolbar again, 50 to 100 ms.
    popup
        .widthAnchor()
        .constraintEqualToConstant(BRANCH_WIDTH)
        .setActive(true);
    ide_ui_common::util::set_label(&popup, Some(t("Branch")));
    popup.setToolTip(Some(&ns(t("Branch wechseln oder anlegen"))));
    item.setView(Some(&popup));
    item.setLabel(&ns(t("Branch")));
    item.setToolTip(Some(&ns(t("Branch wechseln oder anlegen"))));
    let shared = crate::host::state();
    let ivars = (*controller, std::rc::Rc::downgrade(&shared));
    // SAFETY: NSObject's initializer, called once on the newly allocated object.
    let menu: Retained<BranchMenu> = unsafe { msg_send![super(BranchMenu::alloc(mtm).set_ivars(ivars)), init] };
    if let Some(own) = popup.menu() {
        own.setDelegate(Some(ProtocolObject::from_ref(&*menu)));
    }
    shared.toolbar_items.borrow_mut().push(Shown {
        item: Weak::from(&*item),
        popup: Weak::from(&*popup),
        controller: *controller,
        _menu: menu,
    });
    set_hidden(&item, true);
    let panel = if crate::host::style().on_demand {
        GitPanel::attach(&shared, controller)
    } else {
        shared.panels.of(*controller)
    };
    if let Some(panel) = panel {
        panel.refresh_toolbar();
    }
    item
}

/// Hides `item` where macOS can hide a toolbar item, else disables it.
fn set_hidden(item: &NSToolbarItem, hidden: bool) {
    // Each change makes the toolbar lay out all its items again, which takes tens of milliseconds.
    if item.respondsToSelector(sel!(setHidden:)) {
        if item.isHidden() != hidden {
            item.setHidden(hidden);
        }
    } else if item.isEnabled() == hidden {
        item.setEnabled(!hidden);
    }
}

/// Whether the branch of `controller`'s workspace shows in the toolbar of a window in front on screen.
pub(crate) fn shows_branch(shared: &crate::State, controller: Workspace) -> bool {
    shared
        .toolbar_items
        .borrow()
        .iter()
        .filter(|shown| shown.controller == controller)
        .filter_map(|shown| shown.popup.load())
        .any(|popup| {
            popup
                .window()
                .is_some_and(|window| ide_ui_common::util::window_in_front(&window))
        })
}

/// Puts the branches of `controller`'s panel below the head of the pull-down `menu` that is about to open; it stays as
/// it is while they are the same, as AppKit asks again while an item is being chosen.
fn fill(shared: &crate::State, controller: Workspace, menu: &NSMenu) {
    let Some(panel) = shared.panels.of(controller) else {
        return;
    };
    let items = panel.branch_items();
    let look = |item: &NSMenuItem| (item.title().to_string(), item.state(), item.isEnabled());
    let wanted: Vec<_> = items.iter().map(|item| look(item)).collect();
    let shown: Vec<_> = menu.itemArray().iter().skip(1).map(|item| look(&item)).collect();
    if shown == wanted {
        return;
    }
    while menu.numberOfItems() > 1 {
        menu.removeItemAtIndex(1);
    }
    for item in &items {
        menu.addItem(item);
    }
}

impl GitPanel {
    /// Puts the branch into the toolbar items of the panel's workspace; their choices come as they open.
    pub(crate) fn refresh_toolbar(&self) {
        let Some(controller) = self.controller() else { return };
        let shown: Vec<(Retained<NSToolbarItem>, Retained<NSPopUpButton>)> = {
            let Some(state) = self.shared() else { return };
            let mut shown = state.toolbar_items.borrow_mut();
            shown.retain(|s| s.item.load().is_some() && s.controller.is_open());
            shown
                .iter()
                .filter(|s| s.controller == controller)
                .filter_map(|s| Some((s.item.load()?, s.popup.load()?)))
                .collect()
        };
        if shown.is_empty() {
            return;
        }
        let (hidden, title) = {
            let state = self.read();
            let title = match &state.branch.head {
                Some(head) => head.clone(),
                None => {
                    let short = state.branch.commit.as_ref().map_or("", ide_git::CommitId::short);
                    tf("Losgelöst bei {}", &[short])
                }
            };
            // While it loads again, the item keeps what it shows: hiding it would lay out the whole toolbar twice.
            let hidden = match state.phase {
                Phase::Ready => Some(false),
                Phase::Loading => None,
                _ => Some(true),
            };
            (hidden, title)
        };
        for (item, popup) in shown {
            let Some(hidden) = hidden else { continue };
            set_hidden(&item, hidden);
            if hidden {
                continue;
            }
            let Some(menu) = popup.menu() else { continue };
            let shown = menu.numberOfItems() == 1
                && menu
                    .itemAtIndex(0)
                    .is_some_and(|head| head.title().to_string() == title);
            if shown {
                continue;
            }
            menu.removeAllItems();
            let head = NSMenuItem::new(self.mtm());
            head.setTitle(&ns(&title));
            head.setImage(symbol("arrow.triangle.branch", t("Branch")).as_deref());
            menu.addItem(&head);
            ide_ui_common::util::set_label(&popup, Some(&tf("{}: {}", &[t("Branch"), &title])));
        }
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
