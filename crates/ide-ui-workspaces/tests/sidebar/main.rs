//! The sidebar of workspaces as the user and the app drive it: its rows, their switches and menus, renaming in place,
//! dragging rows into another order, the panel in the list's place and the settings button at its foot; besides, the
//! workspaces panel of a folder window and the sheet that picks a server's folder. AppKit makes views on the main
//! thread alone, which the test harness never runs a test on, so this test has a `main` of its own.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

mod browse;
mod fixture;
mod menus;
mod panels;
mod rename;
mod reorder;
mod rows;
mod workspaces;

use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;

fn main() {
    let mtm = MainThreadMarker::new().expect("a test without the harness runs on the main thread");
    let _ = NSApplication::sharedApplication(mtm);
    rows::run(mtm);
    panels::run(mtm);
    menus::run(mtm);
    rename::run(mtm);
    reorder::run(mtm);
    workspaces::run(mtm);
    browse::run(mtm);
}
