//! The Automation module of a window (phase 41): the panel beside the activity bar with the automations of the window's
//! workspace and what waits for the user, and the tab that sets one up and shows its runs. The server runs them; this
//! crate asks it through the app, its [`Host`].

pub mod host;
pub mod lines;
pub mod model;
mod panel;
#[cfg(feature = "selftest")]
pub mod probe;
mod tab;
mod when;

use std::rc::Rc;

use ide_ui_common::workspace_host::Workspace;
use objc2_foundation::NSUUID;

pub use host::{Answer, Host, OpenHost, Place, ServerHost, State, Then, install};
pub use tab::{KeptAutomation, kept_tab, reopen};

fn new_id() -> String {
    NSUUID::UUID().UUIDString().to_string()
}

/// The window shows a folder: its panel lists the automations of the folder's workspace.
pub fn attach(state: &Rc<State>, window: Workspace) {
    window_closed(state, window);
    let panel = panel::AutomationPanel::new(state, window);
    state.panels.insert(state.panels.next_id(), panel.clone());
    panel.show_in(window);
    panel.read();
}

/// The window shows its Automation panel: it reads the server's list anew.
pub fn shown(state: &State, window: Workspace) {
    if let Some(panel) = host::of(state, window) {
        panel.read();
    }
}

/// The window's folder closes: its panel stops reading and goes.
pub fn window_closed(state: &State, window: Workspace) {
    if let Some(panel) = host::of(state, window) {
        panel.stop();
    }
    state.panels.detach(window);
}

fn choose_order(
    target: &objc2::runtime::AnyObject,
    view: &objc2_app_kit::NSView,
    rect: objc2_foundation::NSRect,
    run: &ide_automations::Run,
) {
    use objc2::MainThreadOnly;
    let menu = objc2_app_kit::NSMenu::new(view.mtm());
    add_orders(target, &menu, run);
    let y = if view.isFlipped() {
        rect.origin.y + rect.size.height
    } else {
        rect.origin.y
    };
    menu.popUpMenuPositioningItem_atLocation_inView(None, objc2_foundation::NSPoint::new(rect.origin.x, y), Some(view));
}

/// Each entry keeps the order id it was built for even if the next poll changes the list.
fn add_orders(target: &objc2::runtime::AnyObject, menu: &objc2_app_kit::NSMenu, run: &ide_automations::Run) {
    use ide_ui_common::util::{item, ns, set_target};
    use objc2::MainThreadOnly;
    let mtm = menu.mtm();
    for order in &run.orders {
        let entry = item(mtm, &order.title, Some(objc2::sel!(ideAutomationOrder:)), "");
        // SAFETY: Each menu item retains the NSString that open_order reads back.
        unsafe { entry.setRepresentedObject(Some(&ns(&order.id))) };
        set_target(&entry, target);
        menu.addItem(&entry);
    }
}

fn open_order(window: Workspace, sender: Option<&objc2::runtime::AnyObject>) {
    if let Some(entry) = sender.and_then(|s| s.downcast_ref::<objc2_app_kit::NSMenuItem>())
        && let Some(id) = entry
            .representedObject()
            .and_then(|s| s.downcast::<objc2_foundation::NSString>().ok())
    {
        host::host().show_order(window.id(), &id.to_string());
    }
}
