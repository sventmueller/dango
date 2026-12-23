//! The line under a list or thread that tells how old what it shows is, with the hint to pull for a fresh read until
//! the user has done so once.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, Message};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSString, NSUserDefaults};
use objc2_ui_kit::{
    NSTextAlignment, UIColor, UIContentSizeCategoryAdjusting, UILabel, UIRefreshControl, UITableView, UIView,
};
use splat_i18n::{t, tf};

use super::{Age, age};
use crate::view_kit::{Text, label, later};

/// Set once the user pulled a list or thread to read it afresh.
const PULLED: &str = "companion.pulled-to-refresh";
const SIDE: f64 = 20.0;
const ABOVE: f64 = 8.0;
const BELOW: f64 = 16.0;
const EVERY: Duration = Duration::from_secs(1);

/// How old the last successful read of a screen is, and the table footer that says it.
pub(crate) struct Footer {
    read: Cell<Option<f64>>,
    holder: Retained<UIView>,
    label: Retained<UILabel>,
    /// The text the footer shows, `None` while it is not in the table.
    shown: RefCell<Option<String>>,
    /// Why the last read did not confirm what shows, said after the age (E419).
    reason: RefCell<Option<String>>,
    ticking: Cell<bool>,
}

/// A screen with a [`Footer`] that keeps it current while it shows.
pub(crate) trait Aged: Message + MainThreadOnly + 'static {
    fn footer(&self) -> &Footer;
    /// Brings the footer up to date; whether the screen still shows.
    fn show_age(&self) -> bool;
}

impl Footer {
    /// A footer with nothing read yet; the demo shows a fixed old read when launched with `-stale`, and none otherwise.
    pub(crate) fn new(mtm: MainThreadMarker, demo: bool) -> Footer {
        let label = label(mtm, "", &Text::Footnote.font(), &UIColor::secondaryLabelColor(), 0);
        label.setTextAlignment(NSTextAlignment::Center);
        label.setAdjustsFontForContentSizeCategory(true);
        let holder = UIView::new(mtm);
        holder.addSubview(&label);
        let stale = demo && std::env::args().any(|a| a == "-stale");
        Footer {
            read: Cell::new(stale.then(|| crate::clock::local() - 42_000.0)),
            holder,
            label,
            shown: RefCell::new(None),
            reason: RefCell::new(None),
            ticking: Cell::new(false),
        }
    }

    /// Notes a successful read from iCloud now.
    pub(crate) fn read(&self) {
        self.read.set(Some(crate::clock::local()));
    }

    /// Notes why the last read did not confirm what shows, `None` once one did.
    pub(crate) fn set_reason(&self, reason: Option<String>) {
        *self.reason.borrow_mut() = reason;
    }

    /// Shows the age in `table`'s footer once it is old enough, or takes the footer away; whether the table's content
    /// changed its height.
    pub(crate) fn update(&self, table: &UITableView) -> bool {
        let text = (self.read.get())
            .and_then(|read| age(read, crate::clock::local()))
            .map(|age| line(age, self.reason.borrow().as_deref(), !pulled_once()));
        let Some(text) = text else {
            return self.clear(table);
        };
        let width = table.bounds().size.width;
        if width <= 2.0 * SIDE {
            return false;
        }
        if self.shown.borrow().as_deref() != Some(text.as_str()) {
            self.label.setText(Some(&NSString::from_str(&text)));
        }
        let fits = self.label.sizeThatFits(CGSize::new(width - 2.0 * SIDE, f64::MAX));
        let height = (fits.height + ABOVE + BELOW).ceil();
        let attached = self.shown.replace(Some(text)).is_some();
        let frame = self.holder.frame();
        if attached && (frame.size.width - width).abs() < 0.5 && (frame.size.height - height).abs() < 0.5 {
            return false;
        }
        self.holder
            .setFrame(CGRect::new(CGPoint::ZERO, CGSize::new(width, height)));
        self.label.setFrame(CGRect::new(
            CGPoint::new(SIDE, ABOVE),
            CGSize::new(width - 2.0 * SIDE, height - ABOVE - BELOW),
        ));
        table.setTableFooterView(Some(&self.holder));
        true
    }

    /// Takes the footer out of `table`; whether it was in it.
    pub(crate) fn clear(&self, table: &UITableView) -> bool {
        let had = self.shown.take().is_some();
        if had {
            table.setTableFooterView(None);
        }
        had
    }
}

/// Updates `screen`'s footer now and every second after while it shows.
pub(crate) fn keep_current<T: Aged>(screen: &T) {
    if !screen.show_age() || screen.footer().ticking.replace(true) {
        return;
    }
    tick(screen);
}

fn tick<T: Aged>(screen: &T) {
    let again = later(screen, |this: &T, ()| {
        if this.show_age() {
            tick(this);
        } else {
            this.footer().ticking.set(false);
        }
    });
    let when = DispatchTime::try_from(EVERY).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, move || again(()));
}

/// Notes that the user pulled to refresh when `sender`, which asked for a read, is a refresh control.
pub(crate) fn pulled(sender: Option<&AnyObject>) {
    if sender.is_some_and(|sender| sender.downcast_ref::<UIRefreshControl>().is_some()) && !pulled_once() {
        NSUserDefaults::standardUserDefaults().setBool_forKey(true, &NSString::from_str(PULLED));
    }
}

fn pulled_once() -> bool {
    NSUserDefaults::standardUserDefaults().boolForKey(&NSString::from_str(PULLED))
}

/// The footer's text: the age, then why the last read failed, if it did, then the hint, which goes on a line of its
/// own after a reason so the reason does not break across lines.
fn line(age: Age, reason: Option<&str>, hint: bool) -> String {
    let stand = match age {
        Age::Seconds(n) => tf("Stand vor {} s", &[&n.to_string()]),
        Age::Minutes(n) => tf("Stand vor {} min", &[&n.to_string()]),
        Age::Hours(n) => tf("Stand vor {} h", &[&n.to_string()]),
    };
    let hint = hint.then(|| t("Zum Aktualisieren nach unten ziehen"));
    match (reason, hint) {
        (Some(reason), Some(hint)) => format!("{stand} · {reason}\n{hint}"),
        (Some(reason), None) => format!("{stand} · {reason}"),
        (None, Some(hint)) => format!("{stand} · {hint}"),
        (None, None) => stand,
    }
}
