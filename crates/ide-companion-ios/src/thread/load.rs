//! Reading the thread from CloudKit: one read at a time, of only the tail while the screen holds the thread's base,
//! on a push and every second on its own clock while the thread may change.

use dispatch2::{DispatchQueue, DispatchTime};
use ide_companion::{Demo, Taken, ThreadRead, ThreadView};
use objc2::{DefinedClass, MainThreadOnly};

use super::{POLL, ThreadController};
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

    /// Reads the tail, with the whole thread when the copy needs it or `whole`.
    fn fetch(&self, whole: bool) {
        let whole = whole || self.ivars().copy.borrow().needs_whole();
        let done = later(self, move |this: &Self, read: Option<ThreadRead>| this.fetched(read));
        let session = self.ivars().session.clone();
        let mut asked = false;
        with_cloud(self.mtm(), |cloud| {
            asked = true;
            link::thread_read(cloud, &session, whole, done);
        });
        if !asked {
            self.fetched(None);
        }
    }

    fn fetched(&self, read: Option<ThreadRead>) {
        let whole = read.as_ref().is_some_and(|read| read.whole);
        let taken = read.map_or(Taken::Unchanged, |read| self.ivars().copy.borrow_mut().take(&read));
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
        for done in self.ivars().feed.borrow_mut().show(found) {
            let _ = std::fs::remove_file(done);
        }
        if first || !same || *self.ivars().rows.borrow() != self.ivars().feed.borrow().rows(link::now()) {
            self.redraw();
        }
        self.poll();
    }

    /// While the thread is on screen and may change, reads it every [`POLL`], since a push may come late or not at
    /// all; a tick that finds a read under way skips it.
    pub(super) fn poll(&self) {
        let on_screen = self.viewIfLoaded().is_some_and(|view| view.window().is_some());
        if self.ivars().demo || self.ivars().polling.get() || !on_screen || !self.ivars().feed.borrow().follows_mac() {
            return;
        }
        self.ivars().polling.set(true);
        self.tick();
    }

    fn tick(&self) {
        let again = later(self, |this: &Self, ()| {
            let on_screen = this.viewIfLoaded().is_some_and(|view| view.window().is_some());
            if !on_screen || !this.ivars().feed.borrow().follows_mac() {
                this.ivars().polling.set(false);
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
