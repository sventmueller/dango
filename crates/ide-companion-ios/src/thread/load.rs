//! Reading the thread from CloudKit: one read at a time, of only the tail while the screen holds the thread's base,
//! on a push and every second on its own clock while the thread may change.

use dispatch2::{DispatchQueue, DispatchTime};
use ide_companion::{Demo, Taken, ThreadCopy, ThreadView};
use objc2::{DefinedClass, MainThreadOnly};
use objc2_ui_kit::{UIApplication, UIApplicationState};

use super::{CATCH_UP, POLL, ThreadController};
use crate::age::footer::{self, Aged, Footer};
use crate::app::with_cloud;
use crate::kit::later;
use crate::link;

impl ThreadController {
    /// Reads the thread, from the demo or from CloudKit; asked again while a read is under way, it reads once more
    /// after it, since the record may have changed after that read began.
    pub(super) fn load(&self) {
        if self.ivars().demo {
            let demo = Demo.thread(&self.ivars().session);
            self.show(demo);
            return;
        }
        if self.ivars().loading.replace(true) {
            self.ivars().again.set(true);
            return;
        }
        self.fetch(false);
    }

    /// Reads the tail, with the whole thread when the copy needs it or `whole`; the copy goes along to take in what
    /// was read off the main thread, as parsing a whole thread takes a while.
    fn fetch(&self, whole: bool) {
        let whole = whole || self.ivars().copy.borrow().needs_whole();
        let mut copy = self.ivars().copy.take();
        let done = later(self, move |this: &Self, (copy, taken, read_whole, read)| {
            if read {
                this.ivars().footer.read();
            }
            this.fetched(copy, taken, read_whole);
        });
        let session = self.ivars().session.clone();
        let mut asked = false;
        let mut done = Some(done);
        with_cloud(self.mtm(), |cloud| {
            let Some(done) = done.take() else { return };
            asked = true;
            link::thread_read(cloud, &session, whole, move |read| {
                let read_whole = read.as_ref().is_some_and(|read| read.whole);
                let found = read.is_some();
                let taken = read.map_or(Taken::Unchanged, |read| copy.take(&read));
                done((copy, taken, read_whole, found));
            });
        });
        if !asked {
            self.ivars().loading.set(false);
            self.show(None);
        }
    }

    fn fetched(&self, copy: ThreadCopy, taken: Taken, whole: bool) {
        *self.ivars().copy.borrow_mut() = copy;
        let view = match taken {
            Taken::Whole if !whole => return self.fetch(true),
            Taken::Changed(view) => Some(*view),
            Taken::Unchanged | Taken::Whole => None,
        };
        self.ivars().loading.set(false);
        self.show(view);
        if self.ivars().again.replace(false) {
            self.load();
        }
    }

    /// Shows `found`, or keeps what is shown when it is `None`, drawing only what changed.
    pub(super) fn show(&self, found: Option<ThreadView>) {
        if let Some(control) = self.ivars().table.get().and_then(|t| t.refreshControl()) {
            control.endRefreshing();
        }
        let (first, same) = {
            let feed = self.ivars().feed.borrow();
            let same = found.as_ref().is_none_or(|found| feed.view() == Some(found));
            (!feed.loaded(), same)
        };
        if let Some(found) = found.as_ref().filter(|_| first || !same) {
            let tokens = found.requests.iter().map(|request| request.token.clone()).collect();
            crate::notify::withdraw(vec![(found.session.clone(), tokens)]);
        }
        for done in self.ivars().feed.borrow_mut().show(found) {
            self.ivars().thumbs.borrow_mut().remove(&done);
            let _ = std::fs::remove_file(done);
        }
        let rows = self.ivars().feed.borrow().rows(link::now());
        if first || !same || *self.ivars().rows.borrow() != rows {
            self.redraw_with(rows);
        }
        self.poll();
        footer::keep_current(self);
    }

    /// While the thread is on screen and may change, reads it every [`POLL`], since a push may come late or not at
    /// all; a tick that finds a read under way skips it.
    pub(super) fn poll(&self) {
        let on_screen = self.on_screen();
        if self.ivars().demo || self.ivars().polling.get() || !on_screen || !self.may_change() {
            return;
        }
        self.ivars().polling.set(true);
        self.tick();
    }

    /// Whether the thread shows: its view is in a window and the app is in front, as a window stays in the
    /// background.
    fn on_screen(&self) -> bool {
        let active = UIApplication::sharedApplication(self.mtm()).applicationState() == UIApplicationState::Active;
        active && self.viewIfLoaded().is_some_and(|view| view.window().is_some())
    }

    /// Whether the thread may still change: the Mac runs a turn or waits for this iPhone, or the thread appeared
    /// moments ago and the Mac may not have written it yet.
    fn may_change(&self) -> bool {
        self.ivars().feed.borrow().follows_mac() || self.catching_up()
    }

    /// The thread appeared within [`CATCH_UP`].
    pub(super) fn catching_up(&self) -> bool {
        self.ivars().appeared.get().is_some_and(|at| at.elapsed() < CATCH_UP)
    }

    fn tick(&self) {
        let again = later(self, |this: &Self, ()| {
            if !this.on_screen() || !this.may_change() {
                this.ivars().polling.set(false);
                this.redraw();
                return;
            }
            this.tick();
            if !this.ivars().loading.get() {
                this.load();
            }
        });
        let when = DispatchTime::try_from(POLL).unwrap_or(DispatchTime::NOW);
        let _ = DispatchQueue::main().after(when, move || again(()));
    }
}

impl Aged for ThreadController {
    fn footer(&self) -> &Footer {
        &self.ivars().footer
    }

    fn show_age(&self) -> bool {
        if let Some(table) = self.ivars().table.get() {
            let empty = self.ivars().rows.borrow().is_empty();
            let moved = if empty {
                self.ivars().footer.clear(table)
            } else {
                self.ivars().footer.update(table)
            };
            if moved && self.ivars().stuck.get() && !table.isTracking() {
                self.settle_at_end();
            }
        }
        self.on_screen()
    }
}
