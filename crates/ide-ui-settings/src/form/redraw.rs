//! Drawing a page anew from what it knows, without taking the keyboard from the control the user is at.

use ide_ui_common::util::pin_edges;
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSPopUpButton, NSSwitch, NSView, NSWindow};

/// Shows `views` in `body` in place of what it held; the control that had the keyboard keeps it.
pub fn redraw(body: &NSView, views: &[Retained<NSView>]) {
    let focused = focused(body);
    for old in body.subviews().iter() {
        old.removeFromSuperview();
    }
    let stack = super::stack(body.mtm(), views);
    ide_ui_common::scale::follow(&stack);
    body.addSubview(&stack);
    pin_edges(&stack, body);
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

/// The switches and buttons in `view`, from the top.
fn controls(view: &NSView) -> Vec<Retained<NSView>> {
    let mut found = Vec::new();
    for part in view.subviews().iter() {
        let takes = part.downcast_ref::<NSSwitch>().is_some()
            || part.downcast_ref::<NSButton>().is_some()
            || part.downcast_ref::<NSPopUpButton>().is_some();
        if takes {
            found.push(part);
        } else {
            found.extend(controls(&part));
        }
    }
    found
}
