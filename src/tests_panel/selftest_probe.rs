//! The self-test's hooks of `tests_panel.rs`.

use objc2::rc::Retained;

use crate::window::WindowController;

pub(crate) fn panel_of(controller: &WindowController) -> Option<Retained<ide_ui_tests::TestsPanel>> {
    ide_ui_tests::panel_of(controller.context().tests(), controller.handle())
}
