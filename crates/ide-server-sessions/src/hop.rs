//! The way of work off the main thread and of what it found back onto it (E430).

use dispatch2::MainThreadBound;
use objc2::MainThreadMarker;

/// Runs `f`, a call that may wait for a server, on a thread of its own.
pub fn off_main(f: impl FnOnce() + Send + 'static) {
    if let Err(error) = spawn("server-call", f) {
        ide_core::diag::report("server", format!("cannot ask the server: {error}"));
    }
}

/// Runs `f` on a new thread named `name`; where none starts, `f` is dropped here.
pub(super) fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    ide_core::thread::detach(name, f).map_err(|unstarted| unstarted.error)
}

/// `then` on the main thread, for a worker to call with what it found; dropped unrun where nothing runs the main
/// thread, as in a unit test.
pub fn on_main<T: Send + 'static>(then: impl FnOnce(T) + 'static) -> Box<dyn FnOnce(T) + Send> {
    let Some(mtm) = MainThreadMarker::new() else {
        return Box::new(drop);
    };
    let then: Box<dyn FnOnce(T)> = Box::new(then);
    let bound = MainThreadBound::new(then, mtm);
    Box::new(move |value| {
        ide_core::main_thread::main_soon(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                let then = bound.into_inner(mtm);
                ide_core::main_thread::guarded((), || then(value));
            }
        });
    })
}
