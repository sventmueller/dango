//! Tells the user about the recovery copies that could not be read, whose files are kept.

use std::path::{Path, PathBuf};

use ide_document::recovery::Recovery;
use ide_ui_common::alert::{Alert, Role};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlertSecondButtonReturn, NSWorkspace};
use objc2_foundation::{NSArray, NSURL};
use splat_i18n::{t, tf};

use crate::util::{main_on_run_loop, ns};
use crate::window::AppContext;

/// Says on the front window, once it shows, that `count` copies of `recovery` could not be read.
pub(super) fn tell(cx: &AppContext, recovery: &Recovery, count: usize) {
    if count == 0 {
        return;
    }
    let (back, folder) = (cx.back(), recovery.damaged_dir());
    main_on_run_loop(move || {
        back.with(|cx| show(cx, count, folder));
    });
}

fn show(cx: &AppContext, count: usize, folder: PathBuf) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let alert = Alert::new(mtm, &message(count))
        .warning()
        .informative(t(
            "Nicht gesicherte Änderungen daraus fehlen in den geöffneten Dokumenten. Die Dateien bleiben erhalten.",
        ))
        .button(t("OK"), Role::Plain)
        .button(t("Im Finder zeigen"), Role::Plain);
    let answered = move |response| {
        if response == NSAlertSecondButtonReturn {
            reveal(&folder);
        }
    };
    match crate::window::frontmost_in(cx, mtm).and_then(|front| front.window()) {
        Some(front) => alert.sheet(&front, answered),
        None => answered(alert.run_modal()),
    }
}

fn reveal(folder: &Path) {
    let url = NSURL::fileURLWithPath(&ns(&folder.to_string_lossy()));
    NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
}

fn message(count: usize) -> String {
    if count == 1 {
        t("Eine Wiederherstellungskopie ließ sich nicht lesen").to_string()
    } else {
        tf(
            "{} Wiederherstellungskopien ließen sich nicht lesen",
            &[&count.to_string()],
        )
    }
}
