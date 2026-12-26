//! What the self-test reads from and does with the parts of `browser.rs`, kept out of its production code.

use super::*;

pub(crate) use ide_ui_browser::probe::Seen;

/// Fills the panel that asks with `texts` and closes it with its first button; whether one asked.
pub(crate) fn answer_asking(texts: &[&str]) -> bool {
    ide_ui_browser::probe::answer_asking(crate::window::app().browser(), texts)
}

/// Presses "Trotzdem öffnen" on the first tab that offers it; whether one did.
pub(crate) fn proceed(controller: &WindowController) -> bool {
    ide_ui_browser::probe::proceed(controller.context().browser(), controller.handle().id())
}

/// Presses the key button of the browser tab in front, as the self-test's user.
pub(crate) fn fill_login(controller: &WindowController) {
    ide_ui_browser::probe::fill_login(controller.context().browser(), controller.handle().id());
}

pub(crate) fn inspect(controller: &WindowController) -> Vec<Seen> {
    ide_ui_browser::probe::inspect(controller.context().browser(), controller.handle().id())
}

/// Whether the browser command `action` of the menu bar applies to the tab in front.
pub(crate) fn validate(controller: &WindowController, action: objc2::runtime::Sel) -> bool {
    ide_ui_browser::validate(controller.context().browser(), controller.handle().id(), action)
}
