//! The menu of the orders a run made, from which the user opens one.

use ide_automations::{Run, RunOrder};
use ide_ui_common::util::{item, ns, set_target};
use ide_ui_common::workspace_host::Workspace;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{NSMenu, NSMenuItem, NSView};
use objc2_foundation::{NSPoint, NSRect, NSString};

use crate::host::host;

/// The first order of `run` that this server has; another server's opens only there.
pub(crate) fn first_here(run: &Run) -> Option<&RunOrder> {
    run.orders.iter().find(|order| order.server.is_none())
}

pub(crate) fn choose_order(target: &AnyObject, view: &NSView, rect: NSRect, run: &Run) {
    let menu = NSMenu::new(view.mtm());
    add_orders(target, &menu, run);
    let y = if view.isFlipped() {
        rect.origin.y + rect.size.height
    } else {
        rect.origin.y
    };
    menu.popUpMenuPositioningItem_atLocation_inView(None, NSPoint::new(rect.origin.x, y), Some(view));
}

/// Each entry keeps the order id it was built for even if the next poll changes the list.
pub(crate) fn add_orders(target: &AnyObject, menu: &NSMenu, run: &Run) {
    let mtm = menu.mtm();
    for order in &run.orders {
        let entry = item(mtm, &order.title, Some(sel!(ideAutomationOrder:)), "");
        // SAFETY: Each menu item retains the NSString that open_order reads back.
        unsafe { entry.setRepresentedObject(Some(&ns(&order.id))) };
        set_target(&entry, target);
        menu.addItem(&entry);
    }
}

pub(crate) fn open_order(window: Workspace, sender: Option<&AnyObject>) {
    if let Some(entry) = sender.and_then(|s| s.downcast_ref::<NSMenuItem>())
        && let Some(id) = entry.representedObject().and_then(|s| s.downcast::<NSString>().ok())
    {
        host().show_order(window.id(), &id.to_string());
    }
}
