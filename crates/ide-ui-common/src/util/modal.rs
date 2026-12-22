//! Work for the main thread that also runs while a modal session holds it.

use ide_core::main_thread::guarded;

/// `main_on_run_loop` that also runs `f` while a modal session or a quit that waits for its answer turns the run loop,
/// whose mode the common modes leave out.
pub fn main_in_modal_too(f: impl FnOnce() + Send + 'static) {
    perform_in_modal_too(f);
}

/// `main_in_modal_too` from the main thread, for work that stays on it.
pub fn later_in_modal_too(_: objc2::MainThreadMarker, f: impl FnOnce() + 'static) {
    perform_in_modal_too(f);
}

/// Queues `f`, which may go to the main thread or is there already.
fn perform_in_modal_too(f: impl FnOnce() + 'static) {
    let f = std::cell::Cell::new(Some(f));
    let block = block2::RcBlock::new(move || {
        guarded((), || {
            if let Some(f) = f.take() {
                f();
            }
        });
    });
    // SAFETY: Reading a constant Foundation exports.
    let common = unsafe { objc2_foundation::NSRunLoopCommonModes };
    // AppKit's `NSModalPanelRunLoopMode`, whose value is its name.
    let modal = objc2_foundation::ns_string!("NSModalPanelRunLoopMode");
    let modes = objc2_foundation::NSArray::from_slice(&[common, modal]);
    // SAFETY: Both callers hand over only what may be used on the main thread, where the main run loop calls the block.
    unsafe { objc2_foundation::NSRunLoop::mainRunLoop().performInModes_block(&modes, &block) };
    if let Some(main) = objc2_core_foundation::CFRunLoop::main() {
        main.wake_up();
    }
}
