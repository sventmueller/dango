//! Shows the terminal's last lines where nothing streams, looks for them as [`Lines`] says, and sends the keys pressed
//! as commands.

use std::time::{Duration, Instant};

use ide_companion::{Action, Detail, Want};
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadOnly};
use splat_i18n::t;

use super::super::frames::Front;
use super::super::keys::BarKey;
use super::super::lines::Look;
use super::super::reaching::Way;
use super::LiveController;
use crate::context::with_cloud;
use crate::{link, screen, view_kit};

/// How long after something was typed the lines are fetched, so its output is there.
const AFTER_TYPING: Duration = Duration::from_millis(1000);

impl LiveController {
    /// Whether the terminal's Mac takes keys as commands.
    pub(super) fn takes_keys(&self) -> bool {
        self.ivars().demo
            || crate::context::sender(self.mtm())
                .abilities
                .types(&self.ivars().session)
    }

    fn looks(&self, round: u64) -> bool {
        self.ivars().lines.borrow().is_current(round) && self.way() == Way::Lines
    }

    /// Fetches the lines by command.
    pub(super) fn fetch(&self) {
        let ivars = self.ivars();
        let round = ivars.lines.borrow_mut().fetch(Instant::now());
        let want = Want::Terminal {
            session: ivars.session.clone(),
        };
        screen::load(self, self.mtm(), want, ivars.demo, move |this: &Self, found| {
            if !this.looks(round) {
                return;
            }
            match found {
                Ok(Detail::Text(tail)) => {
                    let front = this.ivars().lines.borrow_mut().take(tail);
                    this.took_lines(front);
                }
                Ok(_) => this.unreachable(t("Die Antwort des Macs ließ sich nicht lesen.").to_owned()),
                Err(why) => this.unreachable(why.into_reason()),
            }
            this.follow();
        });
    }

    /// Shows the lines that came, with `front` running in front of them.
    fn took_lines(&self, front: Front) {
        let ivars = self.ivars();
        self.reached();
        ivars.front.replace(front);
        if ivars.demo {
            // The demo has the keys and the keyboard of a terminal that streams.
            ivars.reaching.borrow_mut().joined();
        }
        self.show_lines();
        self.arrange();
    }

    /// Sets the lines in the text size of this iPhone, folded to its width.
    pub(super) fn show_lines(&self) {
        let ivars = self.ivars();
        let (Some(canvas), Some((columns, rows))) = (self.canvas(), ivars.room.get()) else {
            return;
        };
        let Some(lines) = ivars.lines.borrow().folded(columns) else {
            return;
        };
        canvas.change(|screen| {
            screen.resize(columns, rows);
            screen.show_lines(&lines);
        });
        self.place();
    }

    /// Looks again in a moment.
    fn follow(&self) {
        let ivars = self.ivars();
        if ivars.demo {
            return;
        }
        let (round, pause) = {
            let mut lines = ivars.lines.borrow_mut();
            (lines.begin(), lines.pause())
        };
        let weak = Weak::from(self);
        crate::later::after(self.mtm(), pause, move |_| {
            let Some(this) = weak.load() else { return };
            if !this.looks(round) || !this.watched() {
                return;
            }
            let look = this.ivars().lines.borrow().next(Instant::now());
            match look {
                Look::Fetch => this.fetch(),
                Look::Read => this.read_record(round),
            }
        });
    }

    fn read_record(&self, round: u64) {
        let done = view_kit::later(self, move |this: &Self, found: Option<(f64, Detail)>| {
            if !this.looks(round) {
                return;
            }
            let front = this.ivars().lines.borrow_mut().heard(found);
            if let Some(front) = front {
                this.took_lines(front);
            }
            this.follow();
        });
        let mut done = Some(done);
        with_cloud(self.mtm(), |cloud| {
            if let Some(done) = done.take() {
                link::live(cloud, &self.ivars().session, done);
            }
        });
        if let Some(done) = done {
            done(None);
        }
    }

    /// Sends `key` as a command, with those pressed while the one before is under way.
    pub(super) fn command(&self, key: BarKey) {
        let ivars = self.ivars();
        if key == BarKey::Interrupt {
            let action = Action::Interrupt {
                session: ivars.session.clone(),
            };
            return self.perform(action, |_, _| {});
        }
        if self.takes_keys() && ivars.lines.borrow_mut().press(key) {
            self.send_keys();
        }
    }

    fn send_keys(&self) {
        let action = self.ivars().lines.borrow_mut().send(&self.ivars().session);
        let Some(action) = action else { return };
        self.perform(action, |this, done| {
            this.ivars().lines.borrow_mut().sent(done);
            this.send_keys();
        });
    }

    /// Has the Mac carry out `action`, then fetches what came of it.
    pub(super) fn perform(&self, action: Action, then: impl FnOnce(&Self, bool) + 'static) {
        screen::perform(self, action, self.ivars().demo, move |this: &Self, done| {
            then(this, done);
            let weak = Weak::from(this);
            crate::later::after(this.mtm(), AFTER_TYPING, move |_| {
                if let Some(this) = weak.load()
                    && this.way() == Way::Lines
                    && !this.ivars().demo
                    && this.watched()
                {
                    this.fetch();
                }
            });
        });
    }
}
