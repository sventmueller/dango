//! How a scenario's launch ends once its checks are written: the app quits as from its menu, or the way the
//! scenario checks, such as by closing its last window.

use std::time::Duration;

use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;

use super::write_report;

pub(crate) fn finish(scenario: &str) {
    finish_by(scenario, |app| {
        // From a run loop timer, not this dispatch block: while a block of the main queue runs, the queue cannot run
        // the block with `replyToApplicationShouldTerminate:` that quitting waits for when processes are still running.
        let object: &objc2::runtime::NSObject = app;
        // SAFETY: `terminate:` takes the sender, here none; the run loop retains the application until the call.
        unsafe {
            objc2_foundation::NSObjectNSDelayedPerforming::performSelector_withObject_afterDelay(
                object,
                objc2::sel!(terminate:),
                None,
                0.0,
            );
        }
    });
}

/// Ends `scenario` as `finish` does, with `quit` ending the app the way the scenario checks, such as closing its last
/// window; an app that does not end within ten seconds fails the run.
pub(crate) fn finish_by(scenario: &str, quit: impl FnOnce(&NSApplication)) {
    write_report(scenario);
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    for window in app.windows().iter() {
        if let Some(sheet) = window.attachedSheet() {
            window.endSheet(&sheet);
        }
    }
    // A quit that hangs fails the run with its own exit status instead of the runner's two-minute timeout.
    let main = ide_health::main_stack::MainThread::current();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(10));
        let frames: Vec<String> = main
            .as_ref()
            .map(ide_health::main_stack::MainThread::sample)
            .unwrap_or_default()
            .into_iter()
            .take(40)
            .map(ide_health::main_stack::describe)
            .collect();
        let stack = frames.join(" | ");
        crate::diag::report(
            "selftest",
            format!("the app did not quit within 10 s; main thread: {stack}"),
        );
        std::process::exit(3);
    });
    quit(&app);
}
