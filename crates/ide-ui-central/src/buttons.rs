//! The buttons that stand for the main way on.

use ide_ui_common::util::ns;
use ide_ui_common::{build, paint};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2_app_kit::{NSButton, NSTintProminence};
use objc2_foundation::NSObjectProtocol;

/// Draws `button` as the main action of its card. Return does not press it: that belongs to the text being written.
pub(crate) fn prominent(button: &NSButton) {
    if button.respondsToSelector(objc2::sel!(setTintProminence:)) {
        button.setTintProminence(NSTintProminence::Primary);
    } else {
        button.setBezelColor(Some(&paint::accent_ground()));
    }
}

/// The button of the default way in a sheet, which Return presses.
pub(crate) fn default_button(
    mtm: MainThreadMarker,
    title: &str,
    target: &AnyObject,
    action: Sel,
) -> Retained<NSButton> {
    let button = build::push_button(mtm, title, target, action);
    button.setKeyEquivalent(&ns("\r"));
    button
}
