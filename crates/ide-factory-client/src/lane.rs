//! Work on a project's files off the main thread, on the lane of its store.

use std::cell::Cell;
use std::sync::Arc;

use ide_core::lane::{DISK, Lane};
use ide_document::Store;
use ide_leitstand::{MainBound, MainThread};

use crate::Then;

/// Runs `work` on the lane of `store`, without one on that of this Mac's disk; `then` hears its answer on the main
/// thread, or `not_run` where the lane took no more work or the work panicked.
pub(crate) fn run<T: Send + 'static>(
    store: Option<&Arc<dyn Store>>,
    work: impl FnOnce() -> T + Send + 'static,
    not_run: fn() -> T,
    mtm: MainThread,
    then: Then<T>,
) {
    let lane: &Lane = store.map_or(&DISK, |store| store.lane());
    let then = Arc::new(MainBound::new(Cell::new(Some(then)), mtm));
    let answer = Arc::clone(&then);
    let queued = lane.ask(work, move |done: Option<T>| {
        ide_core::main_thread::main_soon(move || {
            if let Some(then) = MainThread::new().and_then(|mtm| answer.get(mtm).take()) {
                then(done.unwrap_or_else(not_run));
            }
        });
    });
    if queued.is_err()
        && let Some(then) = then.get(mtm).take()
    {
        then(not_run());
    }
}
