//! The question before a window or the app closes although a bug kept the app from checking for unsaved changes.

use ide_ui_common::alert::{Alert, Role};
use objc2::MainThreadMarker;
use objc2_app_kit::NSAlertSecondButtonReturn;
use splat_i18n::t;

/// What is about to close unchecked.
#[derive(Clone, Copy)]
pub(crate) enum Unchecked {
    Window,
    App,
}

/// Whether the user closes `what` although the check for unsaved changes failed.
pub(crate) fn closes(mtm: MainThreadMarker, what: Unchecked) -> bool {
    question(mtm, what).run_modal() == NSAlertSecondButtonReturn
}

fn question(mtm: MainThreadMarker, what: Unchecked) -> Alert {
    let (title, close) = match what {
        Unchecked::Window => (t("Fenster trotzdem schließen?"), t("Trotzdem schließen")),
        Unchecked::App => (t("Trotzdem beenden?"), t("Trotzdem beenden")),
    };
    Alert::new(mtm, title)
        .warning()
        .informative(t(
            "Die Prüfung auf ungesicherte Änderungen ist fehlgeschlagen. Was nicht gesichert ist, geht dabei verloren.",
        ))
        .button(t("Abbrechen"), Role::CancelOnReturn)
        .button(close, Role::Destructive)
}
