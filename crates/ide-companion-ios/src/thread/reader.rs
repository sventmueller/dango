//! Reading the open thread: one read at a time, of only the tail while the screen holds the thread's base, on a push
//! and on its own clock (E411).

use std::cell::RefCell;
use std::time::Instant;

use dispatch2::{DispatchQueue, DispatchTime};
use objc2::{DefinedClass, MainThreadOnly};

use super::ThreadController;
use crate::context::with_cloud;
use crate::direct::route::Route;
use crate::link;
use crate::thread_model::clock::Clock;
use crate::thread_model::reading::{Behind, Came, Next, Reading, reason};
use crate::view_kit::later;

#[derive(Default)]
pub(super) struct Reader {
    reading: RefCell<Reading>,
    clock: RefCell<Clock>,
}

impl Reader {
    /// Reads `thread`, or reads it once more after the read under way.
    pub(super) fn load(&self, thread: &ThreadController) {
        if self.reading.borrow_mut().ask() {
            self.fetch(thread, false);
        }
    }

    /// Reads the tail, with the whole thread when the copy needs it or `whole`; parsing a whole thread takes a while, so
    /// the copy takes in what was read off the main thread.
    fn fetch(&self, thread: &ThreadController, whole: bool) {
        let session = thread.session();
        let start = self.reading.borrow_mut().start(&session, whole);
        let done = later(thread, |thread: &ThreadController, came| {
            thread.ivars().reader.came(thread, came);
        });
        let mut done = Some((start, done));
        with_cloud(thread.mtm(), |cloud| {
            let Some((start, done)) = done.take() else { return };
            link::thread_read(cloud, &session, start.whole, move |read| {
                let mut copy = start.copy;
                let whole = read.as_ref().is_ok_and(|read| read.whole);
                let taken = read.map(|read| copy.take(&read));
                done(Came {
                    tag: start.tag,
                    copy,
                    taken,
                    whole,
                });
            });
        });
        if done.is_some() {
            self.reading.borrow_mut().unasked();
            thread.show(None);
        }
    }

    fn came(&self, thread: &ThreadController, came: Came) {
        let next = self.reading.borrow_mut().came(came, &thread.session());
        match next {
            Next::Afresh => self.load(thread),
            Next::Whole => self.fetch(thread, true),
            Next::Show(view, outcome) => {
                let footer = &thread.ivars().footer;
                if outcome.verified() {
                    footer.read();
                }
                footer.set_reason(reason(outcome).map(str::to_owned));
                thread.show(view.map(|view| *view));
                let again = self.reading.borrow_mut().again();
                if again {
                    self.load(thread);
                }
            }
        }
    }

    /// The thread shows another session from now on, whose reads start afresh.
    pub(super) fn rebound(&self) {
        self.reading.borrow_mut().rebound();
    }

    /// What `thread` shows in place of its history, which has `rows` or none.
    pub(super) fn behind(&self, thread: &ThreadController, rows: bool) -> Behind {
        let ivars = thread.ivars();
        self.reading.borrow().behind(
            &ivars.feed.borrow(),
            &ivars.listing.borrow(),
            rows,
            self.clock.borrow().catching_up(Instant::now()),
            Route::to(&thread.session()).is_direct_only(),
        )
    }

    pub(super) fn appeared(&self) {
        self.clock.borrow_mut().appeared(Instant::now());
    }

    pub(super) fn has_appeared(&self) -> bool {
        self.clock.borrow().has_appeared()
    }

    /// Has `thread` read on the clock from now on while it is on screen, since a push may come late or not at all.
    pub(super) fn poll(&self, thread: &ThreadController) {
        if !thread.reads_on() {
            return;
        }
        let may_change = self.may_change(thread);
        let round = self.clock.borrow_mut().start(may_change);
        if let Some(round) = round {
            self.tick(thread, round);
        }
    }

    /// Whether the thread may still change: the Mac runs a turn or waits for this iPhone, or the thread appeared
    /// moments ago and the Mac may not have written it yet.
    fn may_change(&self, thread: &ThreadController) -> bool {
        thread.ivars().feed.borrow().follows_mac() || self.clock.borrow().catching_up(Instant::now())
    }

    fn tick(&self, thread: &ThreadController, round: u64) {
        let may_change = self.may_change(thread);
        let pause = self.clock.borrow_mut().pause(may_change);
        let again = later(thread, move |thread: &ThreadController, ()| {
            thread.ivars().reader.ticked(thread, round);
        });
        let when = DispatchTime::try_from(pause).unwrap_or(DispatchTime::NOW);
        let _ = DispatchQueue::main().after(when, move || again(()));
    }

    fn ticked(&self, thread: &ThreadController, round: u64) {
        if !self.clock.borrow().current(round) {
            return;
        }
        if !thread.reads_on() {
            self.clock.borrow_mut().stop();
            return thread.redraw();
        }
        self.tick(thread, round);
        if !self.reading.borrow().busy() {
            self.load(thread);
        }
    }
}
