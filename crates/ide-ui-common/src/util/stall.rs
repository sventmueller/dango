//! Notices when the main thread holds up input: the time between two steps of its run loop, without the time it
//! sleeps, is how long a keystroke or a mouse event would have waited. Costs nothing while the app is idle, as the run
//! loop only calls the observer when it runs. The steps go to the app's heartbeat (`ide_health::liveness`), which the
//! watchdog thread reads.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ide_health::liveness::Heartbeat;
use objc2_core_foundation::{CFRetained, CFRunLoop, CFRunLoopActivity, CFRunLoopObserver, kCFRunLoopCommonModes};

/// Longer than this is a stall the user feels: three frames at 60 Hz.
pub const STALL: Duration = Duration::from_millis(50);

/// The threshold of release self-tests, which hold every main thread step to a frame at 60 Hz.
pub const FRAME: Duration = Duration::from_millis(16);

/// The longest step since the last [`take_worst`], in microseconds.
static WORST: AtomicU64 = AtomicU64::new(0);
static OBSERVER: OnceLock<usize> = OnceLock::new();

/// Starts recording the main run loop's steps in `heartbeat`, which also records the callbacks `guarded(..)` runs,
/// and reporting steps that take `threshold` or longer; once, on the main thread.
pub fn install(heartbeat: Arc<Heartbeat>, threshold: Duration) {
    if OBSERVER.get().is_some() {
        return;
    }
    let Some(main) = CFRunLoop::main() else { return };
    ide_health::liveness::install(Arc::clone(&heartbeat));
    let threshold = u64::try_from(threshold.as_micros()).unwrap_or(u64::MAX);
    heartbeat.restart();
    // `contained`, not `guarded`, as the observer is no callback of the app's that the heartbeat should name.
    let block = block2::RcBlock::new(move |_: *mut CFRunLoopObserver, activity: CFRunLoopActivity| {
        ide_core::lane::contained(|| stepped(&heartbeat, activity, threshold));
    });
    // SAFETY: The default allocator and a block that only touches atomics and a copied number; the run loop calls it on
    // the main thread.
    let observer: Option<CFRetained<CFRunLoopObserver>> =
        unsafe { CFRunLoopObserver::with_handler(None, CFRunLoopActivity::AllActivities.0, true, 0, Some(&block)) };
    let Some(observer) = observer else { return };
    // SAFETY: Reading a constant CoreFoundation exports.
    let common = unsafe { kCFRunLoopCommonModes };
    main.add_observer(Some(&observer), common);
    // The run loop holds the observer as long as the app runs; this keeps the one reference that made it.
    let _ = OBSERVER.set(CFRetained::into_raw(observer).as_ptr() as usize);
}

/// Counts the step that ends with `activity`, reporting it from `threshold` microseconds on.
fn stepped(heartbeat: &Heartbeat, activity: CFRunLoopActivity, threshold: u64) {
    let (took, action) = heartbeat.step(activity.contains(CFRunLoopActivity::BeforeWaiting));
    // Waking up ends a sleep, which is not work; entering starts a run whose wait before is the caller's.
    if activity.contains(CFRunLoopActivity::AfterWaiting) || activity.contains(CFRunLoopActivity::Entry) {
        return;
    }
    let took = u64::try_from(took.as_micros()).unwrap_or(u64::MAX);
    WORST.fetch_max(took, Ordering::Relaxed);
    if took >= threshold {
        ide_core::diag::report(
            "main thread",
            format!(
                "held up input for {} ms in {}",
                took / 1000,
                ide_health::liveness::action_text(action)
            ),
        );
    }
}

/// Starts the count of the longest step from now, so that what ran before in the current step does not count.
pub fn restart() {
    if let Some(heartbeat) = ide_health::liveness::installed() {
        heartbeat.restart();
    }
    WORST.store(0, Ordering::Relaxed);
}

/// The longest the main thread held up input since the last call, which starts the count again.
pub fn take_worst() -> Duration {
    Duration::from_micros(WORST.swap(0, Ordering::Relaxed))
}
