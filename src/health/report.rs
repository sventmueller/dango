//! The offer of a report after a run ended without quitting: the masked report in a preview, which the user may copy
//! or take into a new issue on GitHub; nothing is sent otherwise.

use objc2_app_kit::{NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSModalResponse, NSPasteboard};
use objc2_foundation::NSSize;
use splat_i18n::{t, tf};

use crate::util::ns;
use crate::window::AppContext;
use ide_ui_common::alert::{Alert, Role, text};
use ide_ui_common::style;

/// The size of the preview of the report.
const PREVIEW: NSSize = NSSize::new(520.0, 220.0);

/// Shows `report` with the choice to copy it or open an issue with it, as a sheet on the front window if there is one.
pub(super) fn offer(cx: &AppContext, report: String) {
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let name = &ide_core::identity().name;
    let alert = Alert::new(mtm, &tf("{} wurde beim letzten Mal nicht normal beendet", &[name]))
        .informative(t(
            "Dieser Bericht kann helfen, die Ursache zu finden. Geheimnisse sind darin unkenntlich gemacht; er verlässt den Mac nur, wenn du ihn kopierst oder in ein Issue übernimmst.",
        ))
        .accessory(&text::field(
            mtm,
            PREVIEW,
            &style::mono(style::SMALL),
            &report,
            Some(t("Bericht")),
        ))
        .button(t("Issue öffnen"), Role::Plain)
        .button(t("Kopieren"), Role::Plain)
        .button(t("Schließen"), Role::CancelOnEscape);
    let back = cx.back();
    let answered = move |response: NSModalResponse| {
        back.with(|cx| answer(cx, response, &report));
    };
    let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
    match app.mainWindow().or_else(|| app.keyWindow()) {
        Some(window) => alert.sheet(&window, answered),
        None => answered(alert.run_modal()),
    }
}

fn answer(cx: &AppContext, response: NSModalResponse, report: &str) {
    if response == NSAlertFirstButtonReturn {
        copy(report);
        crate::feedback::open_with_report(cx, report);
    } else if response == NSAlertSecondButtonReturn {
        copy(report);
    }
}

fn copy(text: &str) {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    pasteboard.setString_forType(
        &ns(text),
        ide_ui_common::constant!(objc2_app_kit::NSPasteboardTypeString),
    );
}
