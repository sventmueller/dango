//! What the scenarios find in the menu bar.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};

use crate::window::WindowController;

/// The item of the menu bar that sends `action` and that `wanted` picks.
pub(crate) fn menu_item(
    mtm: MainThreadMarker,
    action: Sel,
    wanted: impl Fn(&NSMenuItem) -> bool,
) -> Option<Retained<NSMenuItem>> {
    fn within(menu: &NSMenu, action: Sel, wanted: &dyn Fn(&NSMenuItem) -> bool) -> Option<Retained<NSMenuItem>> {
        menu.itemArray().iter().find_map(|item| {
            if item.action() == Some(action) && wanted(&item) {
                return Some(item);
            }
            item.submenu().and_then(|inner| within(&inner, action, wanted))
        })
    }
    let bar = NSApplication::sharedApplication(mtm).mainMenu()?;
    within(&bar, action, &wanted)
}

/// Sends `action` to `controller`'s window from `item`, as AppKit sends a menu's command.
pub(crate) fn send_to(controller: &WindowController, action: Sel, item: Option<&NSMenuItem>) {
    let sender: Option<&AnyObject> = item.map(|item| item.as_ref());
    // SAFETY: The window's commands take their sender, which may be nil.
    unsafe { NSApplication::sharedApplication(controller.mtm()).sendAction_to_from(action, Some(controller), sender) };
}
