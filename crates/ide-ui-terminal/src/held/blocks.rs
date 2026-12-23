//! The command blocks of a terminal view: what was read of them, what is offered at a failed one, and the overlay that
//! shows them.

pub(crate) mod gutter;
pub(crate) mod model;
pub(crate) mod overlay;

use std::cell::{Cell, RefCell};
use std::time::{Instant, SystemTime};

use ide_terminal::Rgb;
use objc2::rc::Weak;
use objc2_app_kit::NSColor;
use objc2_foundation::{NSDate, NSDateFormatter, NSDateFormatterStyle};
use splat_i18n::tf;

use self::overlay::BlockOverlay;

/// The block overlay of a view and when it last followed the screen.
#[derive(Default)]
pub(crate) struct Blocks {
    pub(crate) overlay: RefCell<Option<Weak<BlockOverlay>>>,
    pub(crate) last: Cell<Option<Instant>>,
    /// A later look at the screen is due.
    pub(crate) pending: Cell<bool>,
    /// The newest block whose finished command was read.
    pub(crate) seen: Cell<Option<u64>>,
    /// The command offered at a failed block.
    pub(crate) offer: RefCell<Option<Offer>>,
    /// How many programs the view started before the one that runs, whose blocks count anew from the first.
    pub(crate) session: Cell<u64>,
}

pub(crate) fn colour(c: Rgb) -> objc2::rc::Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(
        f64::from(c.r) / 255.0,
        f64::from(c.g) / 255.0,
        f64::from(c.b) / 255.0,
        1.0,
    )
}

/// The time of day of `at`, as the user's locale writes it.
fn clock(at: SystemTime) -> String {
    let seconds = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64());
    let date = NSDate::dateWithTimeIntervalSince1970(seconds);
    NSDateFormatter::localizedStringFromDate_dateStyle_timeStyle(
        &date,
        NSDateFormatterStyle::NoStyle,
        NSDateFormatterStyle::MediumStyle,
    )
    .to_string()
}

impl Blocks {
    /// A new program starts in the view: what was read and offered of the blocks of the one before goes.
    pub(crate) fn new_session(&self) {
        self.session.set(self.session.get() + 1);
        self.seen.set(None);
        self.offer.borrow_mut().take();
    }

    pub(crate) fn overlay(&self) -> Option<objc2::rc::Retained<BlockOverlay>> {
        self.overlay.borrow().as_ref().and_then(Weak::load)
    }
}

/// A command the view offers at a failed block, to be typed into the input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Offer {
    /// The block whose command failed.
    pub(crate) block: u64,
    pub(crate) command: String,
    /// What the offer says before the command, such as the program that holds a port.
    pub(crate) reason: Option<String>,
}

impl Offer {
    /// What the offer's button says.
    pub(crate) fn title(&self) -> String {
        let offer = tf("Stattdessen eintippen: {}", &[&self.command]);
        match &self.reason {
            Some(reason) => format!("{reason} · {offer}"),
            None => offer,
        }
    }
}
