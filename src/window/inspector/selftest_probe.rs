//! What the self-test reads from and does with the parts of `inspector.rs`, kept out of its production code.

use super::*;

/// Whether the inspector shows in the tab in front.
pub(crate) fn inspector_shown(controller: &WindowController) -> bool {
    controller.tabs().current().is_some_and(|tab| tab.inspector_shown())
}

/// Whether the inspector shows in each tab, the one in front marked, for the controller-test.
pub(crate) fn inspector_states(controller: &WindowController) -> Vec<(bool, bool)> {
    let current = controller.tabs().current();
    controller
        .tabs()
        .all()
        .iter()
        .map(|tab| {
            (
                tab.inspector_shown(),
                current.as_ref().is_some_and(|c| std::rc::Rc::ptr_eq(c, tab)),
            )
        })
        .collect()
}

pub(crate) fn inspector_width(controller: &WindowController) -> f64 {
    controller.tabs().current().map_or(0.0, |tab| tab.inspector_width())
}

/// Shows the inspector `width` wide in the tab in front, as a drag of its edge leaves it.
pub(crate) fn set_inspector_width(controller: &WindowController, width: f64) {
    controller.inspector().state.set_width(width);
    if let Some(tab) = controller.tabs().current() {
        tab.set_inspector(true, controller.inspector().state.width.get());
    }
    controller.later(|controller| {
        if let Some(tab) = controller.tabs().current() {
            tab.release_inspector();
        }
    });
}

/// What the inspector of `controller` holds.
pub(crate) fn content(controller: &WindowController) -> Option<Retained<NSView>> {
    controller.inspector().state.content.borrow().clone()
}
