//! A background push's wait for the reads and writes it started.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use block2::RcBlock;
use dispatch2::{DispatchQueue, MainThreadBound};
use objc2::MainThreadMarker;
use objc2_ui_kit::UIBackgroundFetchResult;

/// What iOS gives a background push to report with.
type FetchDone = RcBlock<dyn Fn(UIBackgroundFetchResult)>;

/// A background push's wait for the reads and writes it started: iOS hears it is done once the last of them ended, or
/// when the app gives up on them.
pub(crate) struct PushWait {
    done: Mutex<Option<MainThreadBound<FetchDone>>>,
    /// A read or write joined the wait.
    joined: AtomicBool,
}

impl PushWait {
    pub(crate) fn new(mtm: MainThreadMarker, done: FetchDone) -> PushWait {
        PushWait {
            done: Mutex::new(Some(MainThreadBound::new(done, mtm))),
            joined: AtomicBool::new(false),
        }
    }

    pub(crate) fn joined(&self) {
        self.joined.store(true, Ordering::Relaxed);
    }

    /// Tells iOS the push was handled with `result`; only the first call counts.
    pub(crate) fn finish(&self, result: UIBackgroundFetchResult) {
        let Some(done) = self.done.lock().unwrap_or_else(PoisonError::into_inner).take() else {
            return;
        };
        DispatchQueue::main().exec_async(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                done.into_inner(mtm).call((result,));
            }
        });
    }
}

impl Drop for PushWait {
    fn drop(&mut self) {
        self.finish(if self.joined.load(Ordering::Relaxed) {
            UIBackgroundFetchResult::NewData
        } else {
            UIBackgroundFetchResult::NoData
        });
    }
}
