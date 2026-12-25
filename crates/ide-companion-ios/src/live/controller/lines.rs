//! The terminal's last lines where nothing streams, followed over iCloud as its live record brings them (E269), and
//! the keys that go there as commands (E501).

use std::time::{Duration, Instant};

use ide_companion::{Action, Detail, MOST_KEYS, TextTail, Want};
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadOnly};
use splat_i18n::t;

use super::super::fold::folded;
use super::super::frames::Front;
use super::super::keys::BarKey;
use super::super::reaching::Way;
use super::LiveController;
use crate::context::with_cloud;
use crate::{link, screen, view_kit};

/// How often the live record is read while a program runs.
const LIVE: Duration = Duration::from_secs(1);
/// How often the lines are fetched by command, which keeps the Mac writing the record: half of
/// [`ide_companion::LIVE_WATCH_MS`].
const RENEW: Duration = Duration::from_secs(10);
/// The same while no record came, as an older Mac writes none.
const FOLLOW: Duration = Duration::from_secs(3);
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

    /// Begins a new look at the lines, which ends the one before.
    fn look_anew(&self) -> u64 {
        let round = self.ivars().lines.round.get() + 1;
        self.ivars().lines.round.set(round);
        round
    }

    fn looks(&self, round: u64) -> bool {
        self.ivars().lines.round.get() == round && self.way() == Way::Lines
    }

    /// Fetches the lines by command.
    pub(super) fn fetch(&self) {
        let ivars = self.ivars();
        let round = self.look_anew();
        ivars.lines.fetched.set(Some(Instant::now()));
        let want = Want::Terminal {
            session: ivars.session.clone(),
        };
        screen::load(self, self.mtm(), want, ivars.demo, move |this: &Self, found| {
            if !this.looks(round) {
                return;
            }
            match found {
                Ok(Detail::Text(tail)) => this.take_lines(tail),
                Ok(_) => this.unreachable(t("Die Antwort des Macs ließ sich nicht lesen.").to_owned()),
                Err(why) => this.unreachable(why),
            }
            this.follow();
        });
    }

    fn take_lines(&self, tail: TextTail) {
        let ivars = self.ivars();
        self.reached();
        ivars.front.replace(Front::of_running(tail.running.as_deref()));
        ivars.lines.running.replace(tail.running);
        ivars.lines.lines.replace(match tail.reason {
            Some(reason) => vec![reason],
            None if tail.lines.is_empty() => vec![t("Noch keine Ausgabe.").to_owned()],
            None => tail.lines,
        });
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
        let lines = ivars.lines.lines.borrow();
        // Until some came, what streamed last stays.
        if lines.is_empty() {
            return;
        }
        let lines = folded(&lines, usize::from(columns));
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
        let round = self.look_anew();
        let idle = ivars.lines.running.borrow().is_none();
        let weak = Weak::from(self);
        crate::later::after(self.mtm(), if idle { FOLLOW } else { LIVE }, move |_| {
            let Some(this) = weak.load() else { return };
            if !this.looks(round) || !this.watched() {
                return;
            }
            let every = match this.ivars().lines.live_at.get() > 0.0 || idle {
                true => RENEW,
                false => FOLLOW,
            };
            if (this.ivars().lines.fetched.get()).is_none_or(|at| at.elapsed() >= every) {
                this.fetch();
            } else {
                this.read_record(round);
            }
        });
    }

    fn read_record(&self, round: u64) {
        let done = view_kit::later(self, move |this: &Self, found: Option<(f64, Detail)>| {
            if !this.looks(round) {
                return;
            }
            let shown = &this.ivars().lines.live_at;
            if let Some((at, Detail::Text(tail))) = found.filter(|(at, _)| *at > shown.get()) {
                shown.set(at);
                this.take_lines(tail);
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
        let Some(key) = key.named().filter(|_| self.takes_keys()) else {
            return;
        };
        let mut keys = ivars.lines.keys.borrow_mut();
        if keys.len() < MOST_KEYS {
            keys.push(key);
        }
        drop(keys);
        self.send_keys();
    }

    fn send_keys(&self) {
        let lines = &self.ivars().lines;
        if lines.sending.get() || lines.keys.borrow().is_empty() {
            return;
        }
        lines.sending.set(true);
        let action = Action::TypeKeys {
            session: self.ivars().session.clone(),
            keys: lines.keys.take(),
            running: lines.running.borrow().clone(),
        };
        self.perform(action, |this, done| {
            let lines = &this.ivars().lines;
            lines.sending.set(false);
            if !done {
                lines.keys.borrow_mut().clear();
            }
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
