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
    let bound = Unrun(Some(MainThreadBound::new(then, mtm)));
    Box::new(move |value| {
        ide_core::main_thread::main_soon(move || {
            let mut bound = bound;
            if let (Some(mtm), Some(then)) = (MainThreadMarker::new(), bound.0.take()) {
                let then = then.into_inner(mtm);
                ide_core::main_thread::guarded((), || then(value));
            }
        });
    })
}

/// What was to run on the main thread. A [`MainThreadBound`] dropped elsewhere waits for the main thread, which may
/// itself wait for a lock the dropping thread holds; this one goes there without a wait.
struct Unrun<T: 'static>(Option<MainThreadBound<T>>);

impl<T> Drop for Unrun<T> {
    fn drop(&mut self) {
        if let Some(bound) = self.0.take()
            && MainThreadMarker::new().is_none()
        {
            ide_core::main_thread::main_soon(move || drop(bound));
        }
    }
}
