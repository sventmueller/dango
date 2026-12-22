//! The review of a diff and the Git panel's actions, driven by the messages AppKit sends them: their rows, the clicks
//! on their controls and the menus. Their views belong to the main thread, which the test harness never runs a test
//! on, so this test has a `main` of its own.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

mod panel;
mod review;
mod stub;

use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;

fn main() {
    let mtm = MainThreadMarker::new().expect("a test without the harness runs on the main thread");
    let _ = NSApplication::sharedApplication(mtm);
    let scratch = ide_core::testing::scratch("git-views");
    stub::install(scratch.path());
    review::run(mtm);
    panel::run(mtm);
    println!("git views: the review keeps, drops and shuts what the user clicks; the panel's actions wait for trust");
}
