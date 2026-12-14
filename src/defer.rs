//! The turns of the updates that may wait while the user gives input (E331), which the agent tabs, the terminals out
//! of focus and the language servers hand in through their hosts: a turn runs them, oldest first, for at most
//! `ide_core::defer::BUDGET` and leaves the rest to the next; while input came within the last frame it yields until
//! after the next frame, at most `ide_core::defer::YIELDS` times in a row.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use ide_core::defer::{BUDGET, Key, Queue, Turn};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEventType};
use objc2_foundation::NSProcessInfo;

use crate::context::AppContext;
use crate::leitstand::Back;

/// An update that may wait.
pub(crate) type Job = Box<dyn FnOnce()>;

/// How recent input has to be for a turn to yield to it: a frame at 60 Hz.
const FRAME: Duration = Duration::from_millis(16);

/// The updates waiting, in the app context.
#[derive(Default)]
pub(crate) struct Deferred {
    queue: RefCell<Queue<Key, Job>>,
    /// The input an action marked last, which an event sent straight to a window leaves out of `currentEvent`.
    marked: Cell<Option<Instant>>,
}

impl Deferred {
    /// Notes input that came now.
    pub(crate) fn input(&self) {
        self.marked.set(Some(Instant::now()));
    }

    /// What the updates went through so far.
    #[cfg(feature = "selftest")]
    pub(crate) fn stats(&self) -> ide_core::defer::Stats {
        self.queue.borrow().stats()
    }
}

/// Runs `job` in a turn after the input waiting, in place of an update of `key` that has not run yet.
pub(crate) fn put(cx: &AppContext, key: Key, job: Job) {
    let ask = cx.deferred().queue.borrow_mut().put(key, job, Instant::now());
    if ask {
        soon(cx.back());
    }
}

/// `put` for a host, which reaches the app through `back`; at once once the app context is gone.
pub(crate) fn hand_in(back: &Back, key: Key, job: Job) {
    match back.with(std::rc::Rc::clone) {
        Some(cx) => put(&cx, key, job),
        None => job(),
    }
}

fn soon(back: Back) {
    crate::util::main_soon(move || {
        back.with(|cx| turn(cx));
    });
}

/// A turn after the next frame; a turn of its own, so its updates commit with the frame after.
fn after_frame(back: Back) {
    crate::util::after_frame(move || soon(back));
}

fn turn(cx: &AppContext) {
    let deferred = cx.deferred();
    let input = input_within(deferred, FRAME);
    if deferred.queue.borrow_mut().turn(input) == Turn::Wait {
        return after_frame(cx.back());
    }
    let started = Instant::now();
    loop {
        let Some(job) = deferred.queue.borrow_mut().pop(Instant::now()) else {
            break;
        };
        crate::util::guarded((), job);
        if started.elapsed() >= BUDGET {
            break;
        }
    }
    if deferred.queue.borrow_mut().end() {
        after_frame(cx.back());
    }
}

/// Whether a key, a click, a drag or a scroll came within `frame`, from the event queue or as an action marked.
fn input_within(deferred: &Deferred, frame: Duration) -> bool {
    if deferred.marked.get().is_some_and(|at| at.elapsed() < frame) {
        return true;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(event) = NSApplication::sharedApplication(mtm).currentEvent() else {
        return false;
    };
    let input = matches!(
        event.r#type(),
        NSEventType::KeyDown
            | NSEventType::LeftMouseDown
            | NSEventType::LeftMouseDragged
            | NSEventType::RightMouseDown
            | NSEventType::OtherMouseDown
            | NSEventType::ScrollWheel
    );
    let age = NSProcessInfo::processInfo().systemUptime() - event.timestamp();
    input && (0.0..frame.as_secs_f64()).contains(&age)
}
