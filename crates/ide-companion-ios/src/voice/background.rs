//! Time in the background for work the user left the app during.

use std::cell::Cell;
use std::rc::Rc;

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_ui_kit::{UIApplication, UIBackgroundTaskIdentifier, UIBackgroundTaskInvalid};

/// Keeps the app running in the background until it is dropped or iOS grants no more time.
pub(crate) struct BackgroundTime {
    mtm: MainThreadMarker,
    task: Rc<Cell<UIBackgroundTaskIdentifier>>,
}

impl BackgroundTime {
    pub(crate) fn begin(mtm: MainThreadMarker) -> BackgroundTime {
        let task = Rc::new(Cell::new(none()));
        let expiring = Rc::clone(&task);
        // iOS calls the handler on the main thread and ends the app if the task is still open after it.
        let expired = RcBlock::new(move || end(mtm, &expiring));
        task.set(UIApplication::sharedApplication(mtm).beginBackgroundTaskWithExpirationHandler(Some(&expired)));
        BackgroundTime { mtm, task }
    }
}

impl Drop for BackgroundTime {
    fn drop(&mut self) {
        end(self.mtm, &self.task);
    }
}

fn none() -> UIBackgroundTaskIdentifier {
    // SAFETY: the constant is valid for the process's life.
    unsafe { UIBackgroundTaskInvalid }
}

fn end(mtm: MainThreadMarker, task: &Cell<UIBackgroundTaskIdentifier>) {
    let open = task.replace(none());
    if open != none() {
        UIApplication::sharedApplication(mtm).endBackgroundTask(open);
    }
}
