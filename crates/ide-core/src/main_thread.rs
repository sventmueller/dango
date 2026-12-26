//! The main thread: running callbacks from the system without unwinding through its frames, and hopping onto it.

use crate::lane::contained;

/// What a callback from the system does, with `fallback` if a bug in it panics; a panic would otherwise unwind through
/// the system's frames. On the main thread the installed [`crate::callback::Callbacks`] record the caller as the callback
/// that runs.
#[track_caller]
pub fn guarded<R>(fallback: R, f: impl FnOnce() -> R) -> R {
    let caller = std::panic::Location::caller();
    let _entered = objc2_foundation::NSThread::isMainThread_class()
        .then(|| crate::callback::enter_installed(caller))
        .flatten();
    contained(f).unwrap_or(fallback)
}

/// [`guarded`] that has the user `ask`ed after a panic, as where any fixed answer could cost them their work;
/// `fallback` where even the question panics.
#[track_caller]
pub fn guarded_or_ask<R>(fallback: R, ask: impl FnOnce() -> R, f: impl FnOnce() -> R) -> R {
    guarded(None, || Some(f())).unwrap_or_else(|| guarded(fallback, ask))
}

/// The main thread's marker, or `None` reported as a threading bug of the caller when it runs on another thread, so
/// that work which quietly does nothing there shows up in the diagnostics.
#[track_caller]
pub fn marker() -> Option<objc2::MainThreadMarker> {
    let marker = objc2::MainThreadMarker::new();
    if marker.is_none() {
        let caller = std::panic::Location::caller();
        crate::diag::report(
            &format!("main-thread work at {}:{}", caller.file(), caller.line()),
            "called on another thread, so it did nothing",
        );
    }
    marker
}

/// Runs `f` on the main thread when its turn comes. dispatch2 calls it through `extern "C"`, so a panic that left it
/// would end the app. The caller counts as the callback that runs, as with [`guarded`].
#[track_caller]
pub fn main_soon(f: impl FnOnce() + Send + 'static) {
    let caller = std::panic::Location::caller();
    dispatch2::DispatchQueue::main().exec_async(move || {
        let _entered = crate::callback::enter_installed(caller);
        contained(f);
    });
}

/// `main_soon` after `delay`.
#[track_caller]
pub fn main_after(delay: std::time::Duration, f: impl FnOnce() + Send + 'static) {
    let caller = std::panic::Location::caller();
    if let Ok(when) = dispatch2::DispatchTime::try_from(delay) {
        let _ = dispatch2::DispatchQueue::main().after(when, move || {
            let _entered = crate::callback::enter_installed(caller);
            contained(f);
        });
    }
}

/// Runs `f` on the main thread from the run loop instead of the main dispatch queue, for work that may show a modal
/// alert: the queue runs one callback at a time, so a modal session inside one holds up every other until it ends.
pub fn main_on_run_loop(f: impl FnOnce() + Send + 'static) {
    let f = std::cell::Cell::new(Some(f));
    let block = block2::RcBlock::new(move || {
        contained(|| {
            if let Some(f) = f.take() {
                f();
            }
        });
    });
    // SAFETY: The block holds only what may go to another thread, and the main run loop calls it on the main thread.
    unsafe { objc2_foundation::NSRunLoop::mainRunLoop().performBlock(&block) };
    // A block queued on a run loop does not wake it, so an idle main thread would hold it until the next event.
    if let Some(main) = objc2_core_foundation::CFRunLoop::main() {
        main.wake_up();
    }
}

/// Runs `f` on the main thread once AppKit is back in the default run loop mode, that is after a mouse tracking loop
/// such as a table's click has taken its release and before the next event is dispatched.
pub fn after_tracking(f: impl FnOnce() + 'static) {
    let f = std::cell::Cell::new(Some(f));
    let block = block2::RcBlock::new(move || {
        guarded((), || {
            if let Some(f) = f.take() {
                f();
            }
        })
    });
    let Some(main) = objc2_core_foundation::CFRunLoop::main() else {
        return;
    };
    // SAFETY: Reading a constant CoreFoundation exports.
    let default = unsafe { objc2_core_foundation::kCFRunLoopDefaultMode };
    // SAFETY: The main run loop calls the block once, on the main thread, in its default mode.
    unsafe { main.perform_block(default.map(|mode| mode.as_ref()), Some(&block)) };
    // A block queued on a run loop does not wake it, so an idle main thread would hold it until the next event.
    main.wake_up();
}

/// Core Animation commits a frame from a run loop observer of this order before the main thread sleeps.
const CORE_ANIMATION_COMMIT: isize = 2_000_000;

/// Runs `f` on the main thread once the run loop has committed the next frame, such as the first one of a window that
/// just opened; at once where the run loop cannot be observed.
pub fn after_frame(f: impl FnOnce() + 'static) {
    let f = std::rc::Rc::new(std::cell::Cell::new(Some(f)));
    let pending = std::rc::Rc::clone(&f);
    let block = block2::RcBlock::new(
        move |_: *mut objc2_core_foundation::CFRunLoopObserver, _: objc2_core_foundation::CFRunLoopActivity| {
            guarded((), || {
                if let Some(f) = pending.take() {
                    f();
                }
            })
        },
    );
    let main = objc2_core_foundation::CFRunLoop::main();
    // SAFETY: The default allocator and a block the main run loop calls on the main thread, once, as it does not
    // repeat.
    let observer = unsafe {
        objc2_core_foundation::CFRunLoopObserver::with_handler(
            None,
            objc2_core_foundation::CFRunLoopActivity::BeforeWaiting.0,
            false,
            CORE_ANIMATION_COMMIT + 1,
            Some(&block),
        )
    };
    match (main, observer) {
        (Some(main), Some(observer)) => {
            // SAFETY: Reading a constant CoreFoundation exports.
            let common = unsafe { objc2_core_foundation::kCFRunLoopCommonModes };
            main.add_observer(Some(&observer), common);
        }
        _ => {
            if let Some(f) = f.take() {
                f();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn off_the_main_thread_there_is_no_marker() {
        let marker = std::thread::spawn(|| super::marker().is_some()).join();
        assert_eq!(marker.ok(), Some(false));
    }
}
