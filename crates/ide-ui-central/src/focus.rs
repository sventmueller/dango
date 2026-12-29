//! Keeps the keyboard where it was when a page of controls is drawn anew.

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSDatePicker, NSSwitch, NSView, NSWindow};

/// Runs `draw`, which makes the content of `body` anew; the control that had the keyboard keeps it.
pub(crate) fn keeping(body: &NSView, draw: impl FnOnce()) {
    let focused = focused(body);
    draw();
    if let Some((place, window)) = focused
        && let Some(control) = controls(body).get(place)
    {
        window.makeFirstResponder(Some(control));
    }
}

/// Which of the controls in `body` has the keyboard, counted from the top.
fn focused(body: &NSView) -> Option<(usize, Retained<NSWindow>)> {
    let window = body.window()?;
    let focused = window.firstResponder()?.downcast::<NSView>().ok()?;
    let place = controls(body).iter().position(|control| *control == focused)?;
    Some((place, window))
}

/// The switches, menus and buttons in `view` that take the keyboard, from the top.
fn controls(view: &NSView) -> Vec<Retained<NSView>> {
    let mut found = Vec::new();
    for part in view.subviews().iter() {
        let takes = part.downcast_ref::<NSSwitch>().is_some()
            || part.downcast_ref::<NSButton>().is_some()
            || part.downcast_ref::<NSDatePicker>().is_some();
        if takes {
            found.push(part);
        } else {
            found.extend(controls(&part));
        }
    }
    found
}
