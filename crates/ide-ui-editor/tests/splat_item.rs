//! The File menu's entry for Splat asks Launch Services where Splat is only after the app's first frame, as its first
//! answer at the start takes a while. Menus belong to the main thread, which the test harness never runs a test on,
//! so this test has a `main` of its own.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

use objc2::MainThreadMarker;
use objc2_app_kit::NSWorkspace;
use objc2_core_foundation::{CFRunLoop, kCFRunLoopDefaultMode};
use objc2_foundation::NSString;

fn main() {
    let mtm = MainThreadMarker::new().expect("a test without the harness runs on the main thread");
    let item = ide_ui_editor::open_in_splat_menu_item(mtm);
    assert!(
        item.isHidden(),
        "the entry waits for Launch Services until after the first frame"
    );
    let installed = NSWorkspace::sharedWorkspace()
        .URLForApplicationWithBundleIdentifier(&NSString::from_str("local.splat"))
        .is_some();
    // SAFETY: Reading a constant CoreFoundation exports.
    let mode = unsafe { kCFRunLoopDefaultMode };
    // The run loop goes to sleep once, as after a frame, and the lookup's answer comes back to it.
    CFRunLoop::run_in_mode(mode, 1.0, false);
    assert_eq!(item.isHidden(), !installed, "the entry shows where Splat is installed");
    println!("splat item: looked up after the first frame, Splat installed: {installed}");
}
