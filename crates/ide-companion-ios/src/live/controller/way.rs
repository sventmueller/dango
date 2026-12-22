//! How the terminal is reached (E505): streamed as soon as its server answers, by its last lines until then, and why
//! it is not where neither leads there.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use dispatch2::{DispatchQueue, MainThreadBound};
use objc2::rc::Weak;
use objc2::runtime::Bool;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSDictionary, NSURL};
use objc2_ui_kit::{UIApplication, UIApplicationState};
use splat_i18n::{t, tf};

use super::super::frames::{Heard, Said};
use super::super::stream::{News, Stream};
use super::LiveController;
use crate::appearance::{guarded, ns};
use crate::direct::attach::{self, NoStream};
use crate::{direct, remote, screen};

/// How long the first connection may take before the terminal's lines show in the meantime.
const PATIENCE: Duration = Duration::from_secs(2);
/// After how many failures in a row a terminal that streamed shows its lines instead.
const TRIES: u32 = 2;
/// Tailscale's app, and its page in the App Store, which opens it as well.
const TAILSCALE: &str = "tailscale://";
const TAILSCALE_PAGE: &str = "https://apps.apple.com/app/tailscale/id1470499037";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    /// Nothing yet, or again after the connection broke.
    Joining,
    Live,
    /// The last lines, over iCloud or from a server that streams nothing.
    Lines,
    Ended,
}

impl LiveController {
    /// Whether anybody looks at the terminal.
    pub(super) fn watched(&self) -> bool {
        self.ivars().visible.get()
            && UIApplication::sharedApplication(self.mtm()).applicationState() != UIApplicationState::Background
    }

    /// Reaches for the terminal once there is room for it, unless that is under way.
    pub(super) fn start(&self) {
        let ivars = self.ivars();
        if ivars.begun.get() || !self.watched() || ivars.way.get() == Way::Ended || ivars.room.get().is_none() {
            return;
        }
        if let Some(why) = direct::only_listed(&ivars.session) {
            ivars.way.set(Way::Ended);
            self.arrange();
            return screen::empty(self, "terminal", why, None);
        }
        if !ivars.shown.get() {
            screen::loading(self);
        }
        ivars.begun.set(true);
        ivars.tries.set(0);
        if ivars.demo {
            return self.fall_back();
        }
        self.join();
        let round = ivars.round.get();
        let weak = Weak::from(self);
        remote::after(self.mtm(), PATIENCE, move |_| {
            if let Some(this) = weak.load()
                && this.ivars().round.get() == round
                && this.ivars().way.get() == Way::Joining
            {
                this.fall_back();
            }
        });
    }

    /// Lets go of the terminal while nobody looks at it.
    pub(super) fn pause(&self) {
        let ivars = self.ivars();
        ivars.visible.set(false);
        ivars.stream.take();
        ivars.begun.set(false);
        ivars.round.set(ivars.round.get() + 1);
        ivars.lines.round.set(ivars.lines.round.get() + 1);
        if ivars.way.get() != Way::Ended {
            ivars.way.set(Way::Joining);
        }
        self.arrange();
    }

    fn join(&self) {
        let ivars = self.ivars();
        let Some(room) = ivars.room.get() else { return };
        let round = ivars.round.get() + 1;
        ivars.round.set(round);
        let session = ivars.session.clone();
        let weak = Arc::new(MainThreadBound::new(Weak::from(self), self.mtm()));
        let wake = move || {
            let weak = Arc::clone(&weak);
            DispatchQueue::main().exec_async(move || {
                let Some(mtm) = MainThreadMarker::new() else { return };
                if let Some(this) = weak.get(mtm).load() {
                    guarded((), || this.heard(round));
                }
            });
        };
        let stream = Stream::open(
            move || attach::open(&session, ide_product::VERSION, room),
            |work| crate::worker::run("terminal-down", work),
            wake,
        );
        ivars.stream.replace(Some(stream));
    }

    fn heard(&self, round: u64) {
        let ivars = self.ivars();
        if ivars.round.get() != round {
            return;
        }
        let news = ivars.stream.borrow().as_ref().map(Stream::news).unwrap_or_default();
        let Some(canvas) = self.canvas() else { return };
        for news in news {
            match news {
                News::Joined => self.joined(),
                News::Heard(Heard::Output(bytes)) => canvas.change(|screen| screen.take(&bytes)),
                News::Heard(Heard::Size(columns, rows)) => canvas.change(|screen| screen.resize(columns, rows)),
                News::Heard(Heard::Front(front)) => {
                    ivars.front.replace(front);
                }
                News::Heard(Heard::Ended) => {
                    ivars.way.set(Way::Ended);
                    ivars.stream.take();
                    canvas.resignFirstResponder();
                    break;
                }
                News::Heard(Heard::Other) => {}
                News::Gone(why) => {
                    self.gone(&why);
                    break;
                }
            }
        }
        self.arrange();
        self.place();
    }

    fn joined(&self) {
        let ivars = self.ivars();
        ivars.way.set(Way::Live);
        ivars.lines.round.set(ivars.lines.round.get() + 1);
        ivars.tries.set(0);
        ivars.following.set(true);
        self.reached();
        if let Some(canvas) = self.canvas() {
            canvas.change(super::super::screen::Screen::clear);
            canvas.look(None);
        }
        if let Some((columns, rows)) = ivars.room.get() {
            self.say(Said::Size(columns, rows));
        }
        // At the width of a Mac's window the text would be too small to read.
        self.say(Said::Claim);
    }

    /// Takes in that something of the terminal shows.
    pub(super) fn reached(&self) {
        self.ivars().shown.set(true);
        self.ivars().lost.replace(None);
        self.offer(None);
        self.cover(false);
        screen::clear(self);
    }

    /// Hides the terminal and its keys behind a notice.
    fn cover(&self, on: bool) {
        if let Some(parts) = self.ivars().parts.get() {
            parts.canvas.setHidden(on);
            parts.bar.root.setHidden(on);
        }
    }

    fn gone(&self, why: &io::Error) {
        let ivars = self.ivars();
        ivars.stream.take();
        eprintln!("companion: terminal not streamed: {why}");
        if ivars.way.get() == Way::Live {
            ivars.way.set(Way::Joining);
        }
        let lasting = NoStream::of(why);
        ivars.paired.set(lasting.is_none_or(|none| none.paired));
        if lasting.is_some() {
            return self.fall_back();
        }
        if let Some(reason) = direct::refused_for_good(why) {
            screen::alert(self, t("Terminal nicht live"), reason);
            return self.fall_back();
        }
        let tries = ivars.tries.get() + 1;
        ivars.tries.set(tries);
        if tries >= TRIES || !ivars.shown.get() {
            self.fall_back();
        }
        let round = ivars.round.get();
        let weak = Weak::from(self);
        let pause = Duration::from_secs(u64::from(tries.min(5)));
        remote::after(self.mtm(), pause, move |_| {
            if let Some(this) = weak.load()
                && this.ivars().round.get() == round
                && this.watched()
            {
                this.join();
            }
        });
    }

    /// Shows the terminal's last lines until it streams.
    fn fall_back(&self) {
        let ivars = self.ivars();
        if ivars.way.replace(Way::Lines) == Way::Lines {
            return;
        }
        if let Some(canvas) = self.canvas() {
            canvas.resignFirstResponder();
        }
        self.arrange();
        self.fetch();
    }

    /// What the header says of the way.
    pub(super) fn state(&self) -> &'static str {
        let ivars = self.ivars();
        let prefix = ide_companion::mac_prefix(&ivars.session);
        match ivars.way.get() {
            _ if ivars.demo => "",
            Way::Joining => t("Verbindet …"),
            Way::Live => t("Live"),
            Way::Ended => t("Beendet"),
            Way::Lines if ivars.lost.borrow().is_some() => t("Keine Verbindung"),
            Way::Lines if direct::route(prefix).is_some() => t("Verzögert"),
            Way::Lines => t("Über iCloud, verzögert"),
        }
    }

    /// Neither way leads to the terminal, because of `why`.
    pub(super) fn unreachable(&self, why: String) {
        let ivars = self.ivars();
        ivars.lost.replace(Some(why));
        self.arrange();
        if !ivars.shown.get() {
            return self.explain();
        }
        let weak = Weak::from(self);
        let item = screen::bar_item(
            self.mtm(),
            t("Keine Verbindung"),
            Some("wifi.exclamationmark"),
            false,
            move || {
                if let Some(this) = weak.load() {
                    this.explain();
                }
            },
        );
        self.offer(Some(item));
    }

    /// Says why, with the way to Tailscale where that may help.
    fn explain(&self) {
        let ivars = self.ivars();
        let why = ivars.lost.borrow().clone().unwrap_or_default();
        let title = t("Keine Verbindung");
        if ivars.paired.get() {
            let why = tf(
                "{} Unterwegs hilft Tailscale, im eigenen Netz geht es auch ohne.",
                &[&why],
            );
            let mtm = self.mtm();
            let open = move || open_tailscale(mtm);
            if ivars.shown.get() {
                return screen::confirm(self, title, &why, t("Tailscale öffnen"), false, open);
            }
            self.cover(true);
            screen::offer(self, "wifi.exclamationmark", (title, &why), t("Tailscale öffnen"), open);
        } else if ivars.shown.get() {
            screen::alert(self, title, &why);
        } else {
            self.cover(true);
            let weak = Weak::from(self);
            screen::offer(
                self,
                "wifi.exclamationmark",
                (title, &why),
                t("Erneut versuchen"),
                move || {
                    if let Some(this) = weak.load() {
                        screen::loading(&this);
                        this.fetch();
                    }
                },
            );
        }
    }
}

fn open_tailscale(mtm: MainThreadMarker) {
    let page = block2::RcBlock::new(move |opened: Bool| {
        if !opened.as_bool() {
            open(mtm, TAILSCALE_PAGE, None);
        }
    });
    open(mtm, TAILSCALE, Some(&page));
}

fn open(mtm: MainThreadMarker, url: &str, done: Option<&block2::DynBlock<dyn Fn(Bool)>>) {
    let Some(url) = NSURL::URLWithString(&ns(url)) else {
        return;
    };
    // SAFETY: an empty options dictionary is valid for openURL, which calls the handler on the main thread.
    unsafe {
        UIApplication::sharedApplication(mtm).openURL_options_completionHandler(&url, &NSDictionary::new(), done);
    }
}
