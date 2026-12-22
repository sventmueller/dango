//! Reading the thread from CloudKit: one read at a time, of only the tail while the screen holds the thread's base,
//! on a push and every second on its own clock while the thread may change, and further apart while it rests (E411).

use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime};
use ide_companion::{Role, Taken, ThreadCopy, ThreadView};
use objc2::{DefinedClass, MainThreadOnly};
use objc2_ui_kit::{
    UIApplication, UIApplicationState, UIContentUnavailableConfiguration, UIContentUnavailableView, UIImage,
    UITableView,
};
use splat_i18n::t;

use super::{CATCH_UP, POLL, ThreadController};
use crate::app::with_cloud;
use crate::appearance::ns;
use crate::link;
use crate::staleness::footer::{self, Aged, Footer};
use crate::view_kit::later;
use ide_companion::reading::{Outcome, Tag};

impl ThreadController {
    /// Reads the thread, from the demo or from CloudKit; asked again while a read is under way, it reads once more
    /// after it, since the record may have changed after that read began.
    pub(super) fn load(&self) {
        if self.ivars().demo {
            self.show(self.demo_thread());
            return;
        }
        if self.ivars().loading.replace(true) {
            self.ivars().again.set(true);
            return;
        }
        self.fetch(false);
    }

    /// Reads the tail, with the whole thread when the copy needs it or `whole`; the copy goes along to take in what
    /// was read off the main thread, as parsing a whole thread takes a while. The read is tagged with the session and
    /// generation it was asked for (E417).
    fn fetch(&self, whole: bool) {
        let whole = whole || self.ivars().copy.borrow().needs_whole();
        let mut copy = self.ivars().copy.take();
        let session = self.session();
        let tag = self.ivars().reads.borrow().begin(&session);
        let done = later(self, move |this: &Self, (tag, copy, taken, read_whole)| {
            this.fetched(&tag, copy, taken, read_whole);
        });
        let mut asked = false;
        let mut done = Some(done);
        with_cloud(self.mtm(), |cloud| {
            let Some(done) = done.take() else { return };
            asked = true;
            link::thread_read(cloud, &session, whole, move |read| {
                let read_whole = read.as_ref().is_ok_and(|read| read.whole);
                let taken = read.map(|read| copy.take(&read));
                done((tag, copy, taken, read_whole));
            });
        });
        if !asked {
            self.ivars().loading.set(false);
            self.ivars().reads.borrow_mut().ended(Outcome::Unreachable);
            self.show(None);
        }
    }

    fn fetched(&self, tag: &Tag, copy: ThreadCopy, taken: Result<Taken, Option<String>>, whole: bool) {
        if !self.ivars().reads.borrow().current(tag, &self.session()) {
            // Read for the session before a rebind: its copy and what it found are not this thread's.
            self.ivars().loading.set(false);
            self.ivars().again.set(false);
            return self.load();
        }
        *self.ivars().copy.borrow_mut() = copy;
        let outcome = Outcome::of(taken.as_ref().ok());
        let view = match taken {
            Ok(Taken::Whole) if !whole => return self.fetch(true),
            Ok(taken) => {
                self.ivars().reads.borrow_mut().ended(outcome);
                match taken {
                    Taken::Changed(view) => Some(*view),
                    _ => None,
                }
            }
            Err(why) => {
                self.ivars().reads.borrow_mut().unreached(why);
                None
            }
        };
        if outcome.verified() {
            self.ivars().footer.read();
        }
        self.ivars().footer.set_reason(reason(outcome));
        self.ivars().loading.set(false);
        self.show(view);
        if self.ivars().again.replace(false) {
            self.load();
        }
    }

    /// Shows `found`, or keeps what is shown when it is `None`, drawing only what changed.
    pub(super) fn show(&self, mut found: Option<ThreadView>) {
        if let Some(found) = &mut found {
            self.prefer_own_photos(found);
        }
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
        let arrived = self.ivars().feed.borrow_mut().show(found, link::now());
        self.keep_photos(arrived.images);
        if !self.ivars().demo {
            crate::outbox::send::settle(&arrived.commands);
        }
        let rows = self.ivars().feed.borrow().rows(link::now());
        if first || !same || *self.ivars().rows.borrow() != rows {
            self.redraw_with(rows);
        }
        self.poll();
        footer::keep_current(self);
    }

    /// Leaves the pictures of the messages this iPhone sent to the photos it kept of them, which need no fetch.
    fn prefer_own_photos(&self, view: &mut ThreadView) {
        let Some(folder) = crate::sent_images::folder() else {
            return;
        };
        let feed = self.ivars().feed.borrow();
        for line in view
            .lines
            .iter_mut()
            .filter(|line| line.role == Role::User && line.pictures > 0)
        {
            let kept = line.command.as_deref().is_some_and(|command| {
                feed.sent(command).is_some_and(|sent| !sent.images.is_empty())
                    || crate::sent_images::file(&folder, command, 0).exists()
            });
            if kept {
                line.pictures = 0;
            }
        }
    }

    /// What the table shows behind an empty thread: a spinner while the first read is under way or the thread may
    /// still be written, else whether it is empty, could not be reached or could not be read (E419).
    pub(super) fn show_empty(&self, table: &UITableView) {
        let feed = self.ivars().feed.borrow();
        let mtm = self.mtm();
        let outcome = self.ivars().reads.borrow().outcome();
        let unknown = matches!(outcome, Outcome::Pending | Outcome::Missing | Outcome::Current);
        let empty = feed.view().is_none() && self.ivars().rows.borrow().is_empty();
        let tab = self
            .tab_empty()
            .filter(|_| empty && (feed.loaded() || self.ivars().listing.closed.get()));
        let state = if tab.is_none() && (!feed.loaded() || (feed.view().is_none() && self.catching_up() && unknown)) {
            Some(UIContentUnavailableConfiguration::loadingConfiguration(mtm))
        } else if empty {
            let (symbol, text, secondary) = tab.unwrap_or_else(|| match outcome {
                Outcome::Unreachable => (
                    match crate::direct::direct_only(ide_companion::mac_prefix(&self.session())) {
                        Some(_) => "server.rack",
                        None => "icloud.slash",
                    },
                    t("Nicht erreichbar"),
                    (self.ivars().reads.borrow().why().map(str::to_owned))
                        .unwrap_or_else(|| t("Der Verlauf ließ sich weder direkt noch über iCloud lesen.").to_owned()),
                ),
                Outcome::Unreadable => (
                    "exclamationmark.bubble",
                    t("Verlauf nicht lesbar"),
                    t("Diese Version der App kann ihn nicht lesen. Aktualisiere die App.").to_owned(),
                ),
                _ => ("bubble.left.and.bubble.right", t("Kein Verlauf"), String::new()),
            });
            let empty = UIContentUnavailableConfiguration::emptyConfiguration(mtm);
            empty.setImage(UIImage::systemImageNamed(&ns(symbol)).as_deref());
            empty.setText(Some(&ns(text)));
            if !secondary.is_empty() {
                empty.setSecondaryText(Some(&ns(&secondary)));
            }
            Some(empty)
        } else {
            None
        };
        let background = state.map(|state| {
            UIContentUnavailableView::initWithConfiguration(UIContentUnavailableView::alloc(mtm), &state).into_super()
        });
        table.setBackgroundView(background.as_deref());
    }

    /// While the thread is on screen, reads it every [`POLL`] while it may change and ever further apart while it
    /// rests, up to [`QUIET_MOST`], since a push may come late or not at all; a tick that finds a read under way skips
    /// it. A clock that runs slow starts anew once the thread may change.
    pub(super) fn poll(&self) {
        if self.ivars().demo || !self.on_screen() || self.ivars().listing.closed.get() {
            return;
        }
        if self.ivars().polling.get() && (self.ivars().quiet.get() == 0 || !self.may_change()) {
            return;
        }
        self.ivars().polling.set(true);
        self.ivars().quiet.set(0);
        let round = self.ivars().round.get() + 1;
        self.ivars().round.set(round);
        self.tick(round);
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

    fn tick(&self, round: u64) {
        let pause = if self.may_change() {
            self.ivars().quiet.set(0);
            POLL
        } else {
            let quiet = self.ivars().quiet.get().saturating_add(1);
            self.ivars().quiet.set(quiet);
            quiet_pause(quiet)
        };
        let again = later(self, move |this: &Self, ()| {
            if this.ivars().round.get() != round {
                return;
            }
            if !this.on_screen() || this.ivars().listing.closed.get() {
                this.ivars().polling.set(false);
                this.redraw();
                return;
            }
            this.tick(round);
            if !this.ivars().loading.get() {
                this.load();
            }
        });
        let when = DispatchTime::try_from(pause).unwrap_or(DispatchTime::NOW);
        let _ = DispatchQueue::main().after(when, move || again(()));
    }
}

/// Why the last view that shows may no longer be the thread's, for the footer under it.
fn reason(outcome: Outcome) -> Option<String> {
    match outcome {
        Outcome::Unreachable => Some(t("Nicht erreichbar").to_owned()),
        Outcome::Unreadable => Some(t("Verlauf nicht lesbar").to_owned()),
        Outcome::Pending | Outcome::Current | Outcome::Missing | Outcome::Older => None,
    }
}

/// The longest pause between reads of a thread at rest.
const QUIET_MOST: Duration = Duration::from_secs(30);

/// The pause before the read after `quiet` reads in a row found the thread at rest: doubling from [`POLL`].
fn quiet_pause(quiet: u32) -> Duration {
    POLL.saturating_mul(1 << quiet.min(5)).min(QUIET_MOST)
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
