//! The self-test's hooks of `automation.rs`: `ide_ui_automation`'s probe by the window.

use ide_ui_automation::probe as automation;
use objc2::rc::Retained;
use objc2_app_kit::NSWindow;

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

/// Fills the tab with a prompt to a model of the server; whether it took it.
pub(crate) fn fill_connected(controller: &WindowController, name: &str, text: &str) -> bool {
    automation::fill_connected(controller.context().automation(), name, text)
}

pub(crate) fn knows_services(controller: &WindowController) -> bool {
    automation::knows_services(controller.context().automation())
}

pub(crate) fn pick_limited(controller: &WindowController, name: &str) -> bool {
    automation::pick_limited(controller.context().automation(), name)
}

pub(crate) fn pick_model(controller: &WindowController, title: &str) -> bool {
    automation::pick_model(controller.context().automation(), title)
}

pub(crate) fn add_use(controller: &WindowController, step: bool) {
    automation::add_use(controller.context().automation(), step);
}

pub(crate) fn use_sheet(controller: &WindowController) -> Option<Retained<NSWindow>> {
    automation::use_sheet(controller.context().automation())
}

pub(crate) fn type_argument(controller: &WindowController, argument: &str, value: &str) -> bool {
    automation::type_argument(controller.context().automation(), argument, value)
}

pub(crate) fn finish_use(controller: &WindowController) -> bool {
    automation::finish_use(controller.context().automation())
}

pub(crate) fn scroll_to_services(controller: &WindowController, there: bool) {
    automation::scroll_to_services(controller.context().automation(), there);
}

/// Shows the automation `name` as one that waits for the user, until the next read.
pub(crate) fn mark_waiting(controller: &WindowController, name: &str) {
    automation::mark_waiting(controller.context().automation(), controller.handle(), name);
}

pub(crate) fn agree(controller: &WindowController) -> bool {
    automation::agree(controller.context().automation(), controller.handle())
}

pub(crate) fn add_from_template(controller: &WindowController) {
    automation::add_from_template(controller.context().automation(), controller.handle());
}

pub(crate) fn template_sheet(controller: &WindowController) -> Option<Retained<NSWindow>> {
    automation::template_sheet(controller.context().automation(), controller.handle())
}

pub(crate) fn template_is_read(controller: &WindowController) -> bool {
    automation::template_is_read(controller.context().automation(), controller.handle())
}

pub(crate) fn go_on_with_template(controller: &WindowController) {
    automation::go_on_with_template(controller.context().automation(), controller.handle());
}

pub(crate) fn pick_place(controller: &WindowController, place: usize) {
    automation::pick_place(controller.context().automation(), place);
}

pub(crate) fn pick_connection(controller: &WindowController, name: &str) -> bool {
    automation::pick_connection(controller.context().automation(), name)
}

pub(crate) fn pick_action(controller: &WindowController, name: &str) -> bool {
    automation::pick_action(controller.context().automation(), name)
}

pub(crate) fn tick_news(controller: &WindowController) -> bool {
    automation::tick_news(controller.context().automation())
}

pub(crate) fn turn_on(controller: &WindowController) {
    automation::turn_on(controller.context().automation());
}

pub(crate) fn show_trial(controller: &WindowController) {
    automation::show_trial(controller.context().automation());
}
