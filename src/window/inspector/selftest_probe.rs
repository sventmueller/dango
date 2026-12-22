//! What the self-test reads from and does with the parts of `inspector.rs`, kept out of its production code.

use super::*;

/// Whether the inspector shows in the tab in front.
pub(crate) fn inspector_shown(controller: &WindowController) -> bool {
    controller.current_tab().is_some_and(|tab| tab.inspector_shown())
}

/// Whether the inspector shows in each tab, the one in front marked, for the controller-test.
pub(crate) fn inspector_states(controller: &WindowController) -> Vec<(bool, bool)> {
    let current = controller.current_tab();
    controller
        .open_tabs()
        .iter()
        .map(|tab| {
            (
                tab.inspector_shown(),
                current.as_ref().is_some_and(|c| std::rc::Rc::ptr_eq(c, tab)),
            )
        })
        .collect()
}

/// The inspector's width in the tab in front.
pub(crate) fn inspector_width(controller: &WindowController) -> f64 {
    controller.current_tab().map_or(0.0, |tab| tab.inspector_width())
}

/// Shows the inspector `width` wide in the tab in front, as a drag of its edge leaves it.
pub(crate) fn set_inspector_width(controller: &WindowController, width: f64) {
    controller
        .ivars()
        .inspector
        .width
        .set(width.clamp(MIN_WIDTH, MAX_WIDTH));
    if let Some(tab) = controller.current_tab() {
        tab.set_inspector(true, controller.ivars().inspector.width.get());
    }
    controller.later(|controller| {
        if let Some(tab) = controller.current_tab() {
            tab.release_inspector();
        }
    });
}
