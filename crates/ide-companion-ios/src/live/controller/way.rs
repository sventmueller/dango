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
use super::super::reaching::{Gone, Way};
use super::super::stream::{News, Stream};
use super::LiveController;
use crate::appearance::{guarded, ns};
use crate::direct::attach::{self, NoStream};
use crate::direct::route::Route;
use crate::{direct, screen};

/// How long the first connection may take before the terminal's lines show in the meantime.
const PATIENCE: Duration = Duration::from_secs(2);
/// Tailscale's app, and its page in the App Store, which opens it as well.
const TAILSCALE: &str = "tailscale://";
const TAILSCALE_PAGE: &str = "https://apps.apple.com/app/tailscale/id1470499037";

impl LiveController {
    /// Whether anybody looks at the terminal.
    pub(super) fn watched(&self) -> bool {
        self.ivars().visible.get()
            && UIApplication::sharedApplication(self.mtm()).applicationState() != UIApplicationState::Background
    }

    /// Reaches for the terminal once there is room for it, unless that is under way.
    pub(super) fn start(&self) {
        let ivars = self.ivars();
        if self.way() != Way::Away || !self.watched() || ivars.room.get().is_none() {
            return;
        }
        if let Some(why) = Route::to(&ivars.session).only_listed() {
            ivars.reaching.borrow_mut().ended();
            self.arrange();
            return screen::empty(self, "terminal", why, None);
        }
        if !self.shown() {
            screen::loading(self);
        }
        ivars.reaching.borrow_mut().begin();
        if ivars.demo {
            return self.fall_back();
        }
        self.join();
        let round = ivars.reaching.borrow().round();
        let weak = Weak::from(self);
        crate::later::after(self.mtm(), PATIENCE, move |_| {
            if let Some(this) = weak.load()
                && this.waits(round)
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
        ivars.reaching.borrow_mut().pause();
        ivars.lines.round.set(ivars.lines.round.get() + 1);
        self.arrange();
    }

    fn shown(&self) -> bool {
        self.ivars().reaching.borrow().shown()
    }

    fn waits(&self, round: u64) -> bool {
        self.ivars().reaching.borrow().waits(round)
    }

    /// Whether connection `round` is the one there is.
    fn is_current(&self, round: u64) -> bool {
        self.ivars().reaching.borrow().round() == round
    }

    fn join(&self) {
        let ivars = self.ivars();
        let Some(room) = ivars.room.get() else { return };
        let round = ivars.reaching.borrow_mut().connect();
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
        if !self.is_current(round) {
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
                    ivars.reaching.borrow_mut().ended();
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
        ivars.reaching.borrow_mut().joined();
        ivars.lines.round.set(ivars.lines.round.get() + 1);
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
        self.ivars().reaching.borrow_mut().reached();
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
        let (gone, refused) = match (NoStream::of(why), direct::refused_for_good(why)) {
            (Some(NoStream { paired }), _) => (Gone::NoStream { paired }, None),
            (None, Some(reason)) => (Gone::Refused, Some(reason)),
            (None, None) => (Gone::Broken, None),
        };
        let next = ivars.reaching.borrow_mut().gone(gone);
        if let Some(reason) = refused {
            screen::alert(self, t("Terminal nicht live"), reason);
        }
        if next.lines {
            self.fall_back();
        }
        let Some(pause) = next.again else { return };
        let round = ivars.reaching.borrow().round();
        let weak = Weak::from(self);
        crate::later::after(self.mtm(), pause, move |_| {
            if let Some(this) = weak.load()
                && this.is_current(round)
                && this.watched()
            {
                this.join();
            }
        });
    }

    /// Shows the terminal's last lines until it streams.
    fn fall_back(&self) {
        let falls = self.ivars().reaching.borrow_mut().fall_back();
        if !falls {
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
        match self.way() {
            _ if ivars.demo => "",
            Way::Away | Way::Joining => t("Verbindet …"),
            Way::Live => t("Live"),
            Way::Ended => t("Beendet"),
            Way::Lines if ivars.reaching.borrow().lost().is_some() => t("Keine Verbindung"),
            Way::Lines if Route::to(&ivars.session).answers() => t("Verzögert"),
            Way::Lines => t("Über iCloud, verzögert"),
        }
    }

    /// Neither way leads to the terminal, because of `why`.
    pub(super) fn unreachable(&self, why: String) {
        self.ivars().reaching.borrow_mut().unreachable(why);
        self.arrange();
        if !self.shown() {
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
        let (why, paired, shown) = {
            let reaching = self.ivars().reaching.borrow();
            let why = reaching.lost().unwrap_or_default().to_owned();
            (why, reaching.paired(), reaching.shown())
        };
        let title = t("Keine Verbindung");
        if paired {
            let why = tf(
                "{} Unterwegs hilft Tailscale, im eigenen Netz geht es auch ohne.",
                &[&why],
            );
            let mtm = self.mtm();
            let open = move || open_tailscale(mtm);
            if shown {
                return screen::confirm(self, title, &why, t("Tailscale öffnen"), false, open);
            }
            self.cover(true);
            screen::offer(self, "wifi.exclamationmark", (title, &why), t("Tailscale öffnen"), open);
        } else if shown {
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
