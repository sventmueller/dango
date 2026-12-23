//! Work for the main thread after a while.

use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime, MainThreadBound};
use objc2::MainThreadMarker;

use crate::appearance::guarded;

/// Runs `f` on the main thread after `delay`.
pub(crate) fn after(mtm: MainThreadMarker, delay: Duration, f: impl FnOnce(MainThreadMarker) + 'static) {
    let f = MainThreadBound::new(f, mtm);
    let when = DispatchTime::try_from(delay).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, move || {
        if let Some(mtm) = MainThreadMarker::new() {
            let f = f.into_inner(mtm);
            guarded((), || f(mtm));
        }
    });
}
