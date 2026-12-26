//! Watches the network path through Network's path monitor, so the outbox goes once the iPhone is online again (E414).

use std::cell::Cell;
use std::ffi::c_void;

use block2::{DynBlock, RcBlock};
use dispatch2::DispatchQueue;
use objc2::MainThreadMarker;

/// `nw_path_status_satisfied`: the path can be used to send.
const SATISFIED: i32 = 1;

#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    fn nw_path_monitor_create() -> *mut c_void;
    fn nw_path_monitor_set_queue(monitor: *mut c_void, queue: &DispatchQueue);
    fn nw_path_monitor_set_update_handler(monitor: *mut c_void, handler: &DynBlock<dyn Fn(*mut c_void)>);
    fn nw_path_monitor_start(monitor: *mut c_void);
    fn nw_path_get_status(path: *mut c_void) -> i32;
}

/// Starts the monitor for the rest of the run; each change from offline to online sends what waits.
pub(super) fn start(_mtm: MainThreadMarker) {
    let online = Cell::new(None::<bool>);
    let handler = RcBlock::new(move |path: *mut c_void| {
        // SAFETY: Network hands the handler a valid path object for the duration of the call.
        let now = unsafe { nw_path_get_status(path) } == SATISFIED;
        let before = online.replace(Some(now));
        if now
            && before == Some(false)
            && let Some(mtm) = MainThreadMarker::new()
        {
            eprintln!("companion: the network is back, the outbox goes");
            super::kick(mtm);
        }
    });
    // SAFETY: the monitor is created here and kept for the rest of the run, as it is never released; Network copies
    // the handler block, and the main queue, on which the handler then runs, lives as long as the process.
    unsafe {
        let monitor = nw_path_monitor_create();
        if monitor.is_null() {
            return crate::diag::failed("watch the network", &"no path monitor");
        }
        nw_path_monitor_set_queue(monitor, DispatchQueue::main());
        nw_path_monitor_set_update_handler(monitor, &handler);
        nw_path_monitor_start(monitor);
    }
}
