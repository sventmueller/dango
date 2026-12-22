//! The self-test's hooks of `containers_panel.rs`: `ide_ui_containers`'s probe by the window.

use std::path::Path;

pub(crate) use ide_ui_containers::Reach;
use ide_ui_containers::probe as containers;
pub(crate) use ide_ui_containers::probe::Row;

use crate::window::WindowController;

pub(crate) fn attached(controller: &WindowController) -> bool {
    containers::attached(controller.context().containers(), controller.handle())
}

/// The panel's rows and its note.
pub(crate) fn listed(controller: &WindowController) -> (Vec<Row>, String) {
    containers::shown(controller.context().containers(), controller.handle())
}

pub(crate) fn reach(controller: &WindowController) -> Option<Reach> {
    containers::reach(controller.context().containers(), controller.handle())
}

pub(crate) fn context(controller: &WindowController) -> Option<String> {
    containers::context(controller.context().containers(), controller.handle())
}

pub(crate) fn started(controller: &WindowController) -> bool {
    containers::started(controller.context().containers(), controller.handle())
}

pub(crate) fn watching(controller: &WindowController) -> bool {
    containers::watching(controller.context().containers(), controller.handle())
}

pub(crate) fn waiting(controller: &WindowController) -> bool {
    containers::waiting(controller.context().containers(), controller.handle())
}

pub(crate) fn select(controller: &WindowController, label: &str) -> bool {
    containers::select(controller.context().containers(), controller.handle(), label)
}

pub(crate) fn preload_with(controller: &WindowController, path: &Path) {
    containers::preload_with(controller.context().containers(), controller.handle(), path);
}

pub(crate) fn set_path(controller: &WindowController, path: &Path) {
    containers::set_path(controller.context().containers(), controller.handle(), path);
}

pub(crate) fn age_now(controller: &WindowController) {
    containers::age_now(controller.context().containers(), controller.handle());
}

pub(crate) fn stop_watching(controller: &WindowController) {
    containers::stop_watching(controller.context().containers(), controller.handle());
}

/// Does the command titled `title`; whether there is one.
pub(crate) fn perform_titled(controller: &WindowController, title: &str) -> bool {
    containers::perform_titled(controller.context().containers(), controller.handle(), title)
}

/// Whether the Containers menu's item titled `title` is enabled in `controller`'s window.
pub(crate) fn enabled(controller: &WindowController, title: &str) -> bool {
    containers::enabled(controller.context().containers(), controller.handle(), title)
}
