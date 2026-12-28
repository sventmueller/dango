//! The self-test's hooks of `automation.rs`: `ide_ui_automation`'s probe by the window.

use ide_ui_automation::probe as automation;

use crate::window::WindowController;

pub(crate) fn panel_texts(controller: &WindowController) -> Vec<String> {
    automation::panel_texts(controller.context().automation(), controller.handle())
}

pub(crate) fn add(controller: &WindowController) {
    automation::add(controller.context().automation(), controller.handle());
}

pub(crate) fn tab_texts(controller: &WindowController) -> Vec<String> {
    automation::tab_texts(controller.context().automation())
}

pub(crate) fn is_filled(controller: &WindowController) -> bool {
    automation::is_filled(controller.context().automation())
}

/// Fills the tab with a script; whether it took it.
pub(crate) fn fill_script(controller: &WindowController, name: &str, script: &str) -> bool {
    automation::fill(controller.context().automation(), true, name, script)
}

pub(crate) fn save(controller: &WindowController) {
    automation::save(controller.context().automation());
}

pub(crate) fn run_now(controller: &WindowController) {
    automation::run_now(controller.context().automation());
}
