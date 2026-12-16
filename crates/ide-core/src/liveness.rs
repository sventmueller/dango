//! Whether the main thread works or sleeps, since when its current run loop step runs and which callback it is in,
//! recorded without Instruments, and the watchdog thread that reads it to report a hang to `app.log` (E355).

use std::panic::Location;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime};

/// How long one step of the main thread may work before the watchdog reports it.
pub const HANG: Duration = Duration::from_secs(2);

/// How much further the wall clock may move than the monotonic one between two looks before the system counts as
/// having slept in between; the monotonic clock stands still while the Mac sleeps.
const SLEPT: Duration = Duration::from_secs(1);

/// How often the watchdog looks.
const EVERY: Duration = Duration::from_millis(500);

/// How many frames of the blocked main thread a report names.
const FRAMES: usize = 40;

/// Where a callback the app runs from the system was entered, as `guarded(..)` was called.
pub type Action = &'static Location<'static>;

/// The main thread's state, which the main thread writes and the watchdog reads.
pub struct Heartbeat {
    origin: Instant,
    /// When the current run loop step began, in microseconds since `origin`.
    step: AtomicU64,
    sleeping: AtomicBool,
    /// The innermost callback that runs now.
    open: AtomicPtr<Location<'static>>,
    /// The callback entered last in the current step, which stays after it returned.
    last: AtomicPtr<Location<'static>>,
}

impl Default for Heartbeat {
    fn default() -> Self {
        Heartbeat {
            origin: Instant::now(),
            step: AtomicU64::new(0),
            sleeping: AtomicBool::new(false),
            open: AtomicPtr::new(null_mut()),
            last: AtomicPtr::new(null_mut()),
        }
    }
}

/// What the watchdog reads of the heartbeat at one look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pulse {
    /// Whether the run loop waits for events.
    pub sleeping: bool,
    /// When the current step began, as [`Heartbeat::now`] counts.
    pub step: Duration,
    /// The callback that runs, or else the one that ran last in this step.
    pub action: Option<Action>,
}

impl Heartbeat {
    /// The time since the heartbeat was made, on the monotonic clock.
    pub fn now(&self) -> Duration {
        self.origin.elapsed()
    }

    /// A new step of the run loop begins now, `sleeping` when it is the wait for events; the length of the step that
    /// ended, with the callback entered last in it.
    pub fn step(&self, sleeping: bool) -> (Duration, Option<Action>) {
        let now = micros(self.now());
        let began = self.step.swap(now, Ordering::Relaxed);
        self.sleeping.store(sleeping, Ordering::Relaxed);
        let last = self.last.swap(null_mut(), Ordering::Relaxed);
        (Duration::from_micros(now.saturating_sub(began)), action(last))
    }

    /// Starts the current step anew from now, so that what ran before in it does not count.
    pub fn restart(&self) {
        self.step.store(micros(self.now()), Ordering::Relaxed);
    }

    /// What the watchdog sees now.
    pub fn pulse(&self) -> Pulse {
        let open = action(self.open.load(Ordering::Relaxed));
        Pulse {
            sleeping: self.sleeping.load(Ordering::Relaxed),
            step: Duration::from_micros(self.step.load(Ordering::Relaxed)),
            action: open.or_else(|| action(self.last.load(Ordering::Relaxed))),
        }
    }

    /// Records that the callback at `at` runs now; the callback that ran before it, for [`Heartbeat::leave`].
    #[cfg_attr(
        all(not(target_vendor = "apple"), not(test)),
        expect(dead_code, reason = "only the main thread of macOS is recorded")
    )]
    fn enter(&self, at: Action) -> *mut Location<'static> {
        let pointer = std::ptr::from_ref(at).cast_mut();
        self.last.store(pointer, Ordering::Relaxed);
        self.open.swap(pointer, Ordering::Relaxed)
    }

    fn leave(&self, before: *mut Location<'static>) {
        self.open.store(before, Ordering::Relaxed);
    }
}

fn micros(since: Duration) -> u64 {
    u64::try_from(since.as_micros()).unwrap_or(u64::MAX)
}

fn action(pointer: *mut Location<'static>) -> Option<Action> {
    // SAFETY: The heartbeat stores only null or pointers made from `&'static Location<'static>` in `enter`.
    unsafe { pointer.cast_const().as_ref() }
}

static INSTALLED: OnceLock<Arc<Heartbeat>> = OnceLock::new();

/// Makes `heartbeat`, which the app context owns, the one `guarded(..)` records the main thread's callbacks in; the
/// first installation wins.
pub fn install(heartbeat: Arc<Heartbeat>) {
    let _ = INSTALLED.set(heartbeat);
}

/// The installed heartbeat, if the app installed one.
pub fn installed() -> Option<&'static Heartbeat> {
    INSTALLED.get().map(|heartbeat| &**heartbeat)
}

/// A callback of the main thread that runs until it drops, as the installed heartbeat records it.
#[cfg_attr(
    not(target_vendor = "apple"),
    expect(dead_code, reason = "only the main thread of macOS is recorded")
)]
pub(crate) struct Entered(Option<(&'static Heartbeat, *mut Location<'static>)>);

#[cfg_attr(
    not(target_vendor = "apple"),
    expect(dead_code, reason = "only the main thread of macOS is recorded")
)]
impl Entered {
    pub(crate) fn main_thread(at: Action) -> Entered {
        Entered(installed().map(|heartbeat| (heartbeat, heartbeat.enter(at))))
    }

    pub(crate) fn elsewhere() -> Entered {
        Entered(None)
    }
}

impl Drop for Entered {
    fn drop(&mut self) {
        if let Some((heartbeat, before)) = self.0 {
            heartbeat.leave(before);
        }
    }
}

/// A step of the main thread the watchdog reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hang {
    /// How long the step has worked so far.
    pub held: Duration,
    pub action: Option<Action>,
}

/// The watchdog's memory between looks: when it looked last and the step it reported or that spans a sleep.
#[derive(Debug, Default)]
pub struct Watch {
    looked: Option<(Duration, SystemTime)>,
    settled: Option<Duration>,
}

impl Watch {
    /// The hang to report when the heartbeat reads `pulse` at `now` on the monotonic clock and `wall` on the wall
    /// clock: a step that works for more than [`HANG`], once; never the wait for events nor a step the system slept
    /// in.
    pub fn look(&mut self, pulse: &Pulse, now: Duration, wall: SystemTime) -> Option<Hang> {
        let slept = self.looked.replace((now, wall)).is_some_and(|(then, then_wall)| {
            let walked = wall.duration_since(then_wall).unwrap_or_default();
            walked > now.saturating_sub(then) + SLEPT
        });
        if pulse.sleeping {
            return None;
        }
        if slept {
            self.settled = Some(pulse.step);
        }
        if self.settled == Some(pulse.step) {
            return None;
        }
        let held = now.saturating_sub(pulse.step);
        if held <= HANG {
            return None;
        }
        self.settled = Some(pulse.step);
        Some(Hang {
            held,
            action: pulse.action,
        })
    }
}

/// Where a callback was entered, as a report names it.
pub fn action_text(action: Option<Action>) -> String {
    action.map_or_else(|| "no callback of the app".to_string(), ToString::to_string)
}

/// Starts the watchdog thread, which reports to the diagnostics hook when the main thread of `heartbeat` hangs, with
/// the frames of `main` when it can read them.
pub fn watch(heartbeat: Arc<Heartbeat>, main: Option<crate::main_stack::MainThread>) {
    let started = crate::thread::detach("ide-watchdog", move || {
        let mut watch = Watch::default();
        loop {
            // The watchdog's interval is its rate, not a wait for anything.
            std::thread::sleep(EVERY);
            let pulse = heartbeat.pulse();
            if let Some(hang) = watch.look(&pulse, heartbeat.now(), SystemTime::now()) {
                let frames = main
                    .as_ref()
                    .map(crate::main_stack::MainThread::sample)
                    .unwrap_or_default();
                // Frames read after the step ended belong to another one.
                let frames = if heartbeat.pulse().step == pulse.step {
                    frames
                } else {
                    Vec::new()
                };
                crate::diag::report("main thread hang", hang_text(&hang, &frames));
            }
        }
    });
    if let Err(unstarted) = started {
        crate::diag::report("starting the watchdog", unstarted.error);
    }
}

/// The report of `hang`, with the frames of the blocked thread, innermost first, if there are any.
fn hang_text(hang: &Hang, frames: &[usize]) -> String {
    let mut text = format!(
        "working for {} ms in {}",
        hang.held.as_millis(),
        action_text(hang.action)
    );
    if !frames.is_empty() {
        let named: Vec<String> = frames
            .iter()
            .take(FRAMES)
            .map(|&at| crate::main_stack::describe(at))
            .collect();
        text.push_str("; stack: ");
        text.push_str(&named.join(" | "));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn working(since: u64, action: Option<Action>) -> Pulse {
        Pulse {
            sleeping: false,
            step: Duration::from_secs(since),
            action,
        }
    }

    fn at(seconds: u64) -> (Duration, SystemTime) {
        (
            Duration::from_secs(seconds),
            SystemTime::UNIX_EPOCH + Duration::from_secs(seconds),
        )
    }

    #[test]
    fn a_long_step_is_reported_once_with_its_action() {
        let here = Location::caller();
        let mut watch = Watch::default();
        let pulse = working(10, Some(here));
        let (now, wall) = at(11);
        assert_eq!(watch.look(&pulse, now, wall), None, "a second is no hang");
        let (now, wall) = at(13);
        let hang = watch.look(&pulse, now, wall).unwrap();
        assert_eq!(hang.held, Duration::from_secs(3));
        assert_eq!(hang.action, Some(here));
        let (now, wall) = at(20);
        assert_eq!(watch.look(&pulse, now, wall), None, "the same step is reported once");
        let next = working(20, None);
        let (now, wall) = at(23);
        assert!(
            watch.look(&next, now, wall).is_some(),
            "the next long step is reported again"
        );
    }

    #[test]
    fn waiting_for_events_is_never_a_hang() {
        let mut watch = Watch::default();
        let idle = Pulse {
            sleeping: true,
            ..working(0, None)
        };
        for seconds in [1, 5, 60, 3600] {
            let (now, wall) = at(seconds);
            assert_eq!(watch.look(&idle, now, wall), None);
        }
    }

    #[test]
    fn a_step_the_system_slept_in_is_not_reported() {
        let mut watch = Watch::default();
        let pulse = working(10, None);
        let (now, wall) = at(10);
        assert_eq!(watch.look(&pulse, now, wall), None);
        // The monotonic clock moved a second, the wall clock an hour: the Mac slept.
        let slept = (
            Duration::from_secs(11),
            SystemTime::UNIX_EPOCH + Duration::from_secs(3610),
        );
        assert_eq!(watch.look(&pulse, slept.0, slept.1), None);
        let later = (Duration::from_secs(14), slept.1 + Duration::from_secs(3));
        assert_eq!(
            watch.look(&pulse, later.0, later.1),
            None,
            "the step that spans the sleep stays quiet"
        );
        let next = working(14, None);
        let after = (Duration::from_secs(17), later.1 + Duration::from_secs(3));
        assert!(
            watch.look(&next, after.0, after.1).is_some(),
            "a later step counts again"
        );
    }

    #[test]
    fn the_heartbeat_names_the_open_callback_and_else_the_last_one() {
        let heartbeat = Heartbeat::default();
        let outer = Location::caller();
        let before = heartbeat.enter(outer);
        assert_eq!(heartbeat.pulse().action, Some(outer));
        heartbeat.leave(before);
        assert_eq!(
            heartbeat.pulse().action,
            Some(outer),
            "the last callback of the step stays"
        );
        let (_, last) = heartbeat.step(true);
        assert_eq!(last, Some(outer));
        assert!(heartbeat.pulse().sleeping);
        assert_eq!(heartbeat.pulse().action, None, "a new step starts without one");
    }

    #[test]
    fn a_report_names_the_action_and_the_frames() {
        let hang = Hang {
            held: Duration::from_millis(2500),
            action: None,
        };
        assert_eq!(hang_text(&hang, &[]), "working for 2500 ms in no callback of the app");
        let frames = hang_text(&hang, &[0x10, 0x20]);
        assert!(frames.contains("; stack: ") && frames.contains(" | "), "{frames}");
    }
}
