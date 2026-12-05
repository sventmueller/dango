//! The self-test's hooks of `containers_panel.rs`.

use objc2::rc::Retained;

pub(crate) use ide_ui_containers::{ContainersPanel, Reach};

use crate::window::WindowController;

/// The panel of `controller`'s window, for the self-test.
pub(crate) fn panel_of(controller: &WindowController) -> Option<Retained<ContainersPanel>> {
    ide_ui_containers::panel_of(controller.context().containers(), controller.handle())
}

/// Does the command titled `title`, for the self-test; whether there is one.
pub(crate) fn perform_titled(controller: &WindowController, title: &str) -> bool {
    ide_ui_containers::perform_titled(controller.context().containers(), controller.handle(), title)
}

/// Whether the Containers menu's item titled `title` is enabled in `controller`'s window, for the self-test.
pub(crate) fn enabled(controller: &WindowController, title: &str) -> bool {
    ide_ui_containers::enabled(controller.context().containers(), controller.handle(), title)
}
