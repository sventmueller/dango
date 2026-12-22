//! The report offered after a run that ended without quitting (E355): "Kopieren" puts it on the pasteboard, "Issue
//! öffnen" as well and takes it into the problem form, "Schließen" does neither.

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSAlertThirdButtonReturn, NSApplication, NSModalResponse,
    NSPasteboard, NSPasteboardTypeString,
};
use splat_i18n::tf;

use super::{NAME, check, give_up, helpers};
use crate::context::AppContext;

const REPORT: &str = "thread 'main' panicked at src/main.rs:1:1\nthe self-test's report";

/// Answers the offer of the report with each of its buttons in turn, then runs `then`.
pub(super) fn offered(cx: Rc<AppContext>, then: impl FnOnce() + 'static) {
    answer(Rc::clone(&cx), NSAlertSecondButtonReturn, move |shown| {
        check(
            "the report of a run that ended without quitting shows, and Kopieren puts it on the pasteboard",
            shown && pasted().as_deref() == Some(REPORT),
            format!("shown {shown}, pasted {:?}", pasted()),
        );
        let before = crate::probe::feedback_pages(&cx).len();
        NSPasteboard::generalPasteboard().clearContents();
        answer(Rc::clone(&cx), NSAlertFirstButtonReturn, move |shown| {
            let opened = crate::probe::feedback_pages(&cx);
            let form = opened.last().filter(|_| opened.len() == before + 1);
            check(
                "Issue öffnen copies the report and takes it into the problem form",
                shown
                    && pasted().as_deref() == Some(REPORT)
                    && form.is_some_and(|form| form.contains("template=bug.yml") && form.contains("happened=")),
                format!("shown {shown}, opened {opened:?}"),
            );
            NSPasteboard::generalPasteboard().clearContents();
            answer(Rc::clone(&cx), NSAlertThirdButtonReturn, move |shown| {
                check(
                    "Schließen neither copies the report nor opens a form",
                    shown
                        && pasted().is_none_or(|text| text.is_empty())
                        && crate::probe::feedback_pages(&cx).len() == before + 1,
                    format!("shown {shown}, pasted {:?}", pasted()),
                );
                then();
            });
        });
    });
}

/// Offers the report and ends its alert with `response`; `then` learns whether it showed.
fn answer(cx: Rc<AppContext>, response: NSModalResponse, then: impl FnOnce(bool) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else {
        return give_up(NAME, "the self-test runs on the main thread");
    };
    let app = NSApplication::sharedApplication(mtm);
    let Some(window) = app.mainWindow().or_else(|| app.keyWindow()) else {
        let message = tf(
            "{} wurde beim letzten Mal nicht normal beendet",
            &[&ide_core::identity().name],
        );
        let answered = helpers::answer_alert_saying(message, response);
        crate::probe::offer_health_report(&cx, REPORT.to_string());
        return then(answered.get());
    };
    crate::probe::offer_health_report(&cx, REPORT.to_string());
    let shown = window.clone();
    helpers::wait_until(
        move || shown.attachedSheet().is_some(),
        move |shown| {
            if let Some(sheet) = window.attachedSheet() {
                window.endSheet_returnCode(&sheet, response);
            }
            let gone = window.clone();
            helpers::wait_until(move || gone.attachedSheet().is_none(), move |gone| then(shown && gone));
        },
    );
}

fn pasted() -> Option<String> {
    NSPasteboard::generalPasteboard()
        .stringForType(ide_ui_common::constant!(NSPasteboardTypeString))
        .map(|text| text.to_string())
}
