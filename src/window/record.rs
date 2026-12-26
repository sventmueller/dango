//! The record of what the windows show, written down a moment after each change of windows or tabs, so that a crash
//! leaves the latest one behind (E24).

use std::time::Duration;

use ide_window_model::stored;

use super::{AppContext, app};
use crate::util::main_after;

/// How long the record waits after a change, so that a burst of changes writes it once.
const SETTLE: Duration = Duration::from_secs(1);

/// The windows or their tabs changed; the record follows a moment later.
pub(crate) fn changed() {
    let cx = app();
    if cx.session().quitting.get() {
        return;
    }
    ide_ui_companion::changed(cx.companion());
    if cx.session().write_pending.replace(true) {
        return;
    }
    main_after(SETTLE, || {
        let cx = app();
        cx.session().write_pending.set(false);
        remember(&cx);
    });
}

/// Writes down what the windows show now, and each folder's panels.
pub(crate) fn remember(cx: &AppContext) {
    if cx.session().quitting.get() || cx.session().restoring.get() {
        return;
    }
    crate::window::save_layouts(cx);
    let windows = crate::window::records(cx);
    cx.session()
        .write_soon("remembering the windows", move || stored::write(&windows));
}
