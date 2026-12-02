//! What the toolbar shows, for the self-test.

use objc2_app_kit::{NSView, NSWindow};
use objc2_foundation::{NSPoint, NSRect};

use super::{FIELD, ITEM_VIEW, below, item_view_at};
use crate::util::ns;

/// What the input field's switch in `window`'s toolbar shows once AppKit asked it again: its tool tip, whether it is
/// enabled and whether it shows the accent colour of a field that is on.
pub(crate) fn field_switch(window: &NSWindow) -> String {
    let Some(toolbar) = window.toolbar() else {
        return "no toolbar".into();
    };
    toolbar.validateVisibleItems();
    let id = ns(FIELD);
    let Some(item) = toolbar.items().iter().find(|item| *item.itemIdentifier() == *id) else {
        return "no switch".into();
    };
    let on = item.image().is_some_and(|image| !image.isTemplate());
    format!(
        "{} ({}{})",
        item.toolTip().map(|tip| tip.to_string()).unwrap_or_default(),
        if item.isEnabled() { "enabled" } else { "disabled" },
        if on { ", accent" } else { "" }
    )
}

/// The frames in `window` of the agent button, the middle one of the last three, and of the tab bar's "+", and where
/// the button's menu starts.
pub(crate) fn agent_menu(window: &NSWindow) -> Option<(NSRect, NSRect, NSPoint)> {
    fn frame(view: &NSView) -> NSRect {
        view.convertRect_toView(view.bounds(), None)
    }
    let found = std::cell::RefCell::new(Vec::new());
    super::super::new_tab_button::titlebar_view(window, ITEM_VIEW, &|view| {
        found.borrow_mut().push(frame(view));
        false
    });
    let mut frames = found.into_inner();
    frames.sort_by(|a, b| b.origin.x.total_cmp(&a.origin.x));
    let button = *frames.get(1)?;
    let center = NSPoint::new(
        button.origin.x + button.size.width / 2.0,
        button.origin.y + button.size.height / 2.0,
    );
    let view = item_view_at(window, center)?;
    let plus = super::super::new_tab_button::plus_button(window)?;
    Some((frame(&view), frame(&plus), view.convertPoint_toView(below(&view), None)))
}
