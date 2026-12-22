//! What the self-test reads from and does with the parts of `browser.rs`, kept out of its production code.

use super::*;

pub(crate) use ide_ui_browser::probe::{Seen, answer_asking};

/// Presses "Trotzdem öffnen" on the first tab that offers it; whether one did.
pub(crate) fn proceed(controller: &WindowController) -> bool {
    ide_ui_browser::probe::proceed(controller.handle().id())
}

/// Presses the key button of the browser tab in front, as the self-test's user.
pub(crate) fn fill_login(controller: &WindowController) {
    ide_ui_browser::probe::fill_login(controller.handle().id());
}

pub(crate) fn inspect(controller: &WindowController) -> Vec<Seen> {
    ide_ui_browser::probe::inspect(controller.handle().id())
}
