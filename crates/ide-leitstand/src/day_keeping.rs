//! Reading and writing the daily account (E168, E508): read once at the start, written after every change, read again every
//! little while when it could not be, and set aside only when the user goes on without it.

use std::path::Path;
use std::time::Duration;

use ide_factory::InputKind;
use ide_factory::budget::{DailyAccount, Spend};
use ide_factory::checks::Cause;

use super::delivery::{BookNews, Delivery};
use super::not_run::NotRun;
use super::owed::Owed;
use super::{Leitstand, store};
use crate::Host;

/// How long after a failure the account is read or written again.
const AGAIN: Duration = Duration::from_secs(10);

impl Leitstand {
    /// Adds `spend` to the daily account across projects and tells every folder (E168).
    pub(super) fn add_to_day(&self, cx: &dyn Host, service: Option<&str>, spend: &Spend) {
        self.shared.borrow_mut().day.add(self.clock.now().wall, service, spend);
        self.keep_day(cx);
    }

    /// Starts the daily account afresh once its day is over, and tells every folder, even while nothing spends: orders
    /// paused for yesterday's budget go on (E168).
    pub(super) fn roll_day(&self, cx: &dyn Host) {
        let rolled = self.shared.borrow_mut().day.roll(self.clock.now().wall);
        if rolled {
            self.keep_day(cx);
        }
    }

    /// Writes the daily account and hands it to every folder, unless nobody knows it: writing then would lose what
    /// earlier runs spent.
    fn keep_day(&self, cx: &dyn Host) {
        let known = self.shared.borrow().day.known();
        if known.is_ok() {
            save_day(self);
            self.broadcast(cx, &InputKind::Day(known));
        }
    }
}

fn save_day(leitstand: &Leitstand) {
    let Ok(day) = leitstand.shared.borrow().day.known() else {
        return;
    };
    let back = leitstand.back();
    let queued = ide_core::lane::DISK.try_run(move || {
        if let Err(error) = store::save_day(&store::base(), &day) {
            ide_core::diag::report("keeping the daily account", error);
            back.deliver(Delivery::Books(BookNews::DayUnsaved));
        }
    });
    if queued.is_err() {
        ide_core::diag::report("keeping the daily account", "the disk lane took no more work");
        try_later(leitstand);
    }
}

/// Reads the kept account on the disk lane; with `aside`, one that still cannot be read is set aside, and the day
/// counts from zero.
pub(super) fn read_day(leitstand: &Leitstand, aside: bool) {
    let owed = Owed::new(leitstand.back(), |why| {
        Delivery::Books(BookNews::Day(Box::new(Err(why.into()))))
    });
    let wall = leitstand.clock.now().wall;
    let queued = ide_core::lane::DISK.try_run(move || {
        let read = read(&store::base(), aside.then_some(wall));
        owed.answer(Delivery::Books(BookNews::Day(Box::new(read))));
    });
    if queued.is_err() {
        ide_core::diag::report("reading the daily account", "the disk lane took no more work");
    }
}

/// The kept account was read, or not: every folder hears what is known now.
pub(super) fn day_read(leitstand: &Leitstand, cx: &dyn Host, read: Result<DailyAccount, Cause>) {
    let (changed, save, known) = {
        let mut shared = leitstand.shared.borrow_mut();
        let before = shared.day.known();
        let save = shared.day.take_in(read, leitstand.clock.now().wall);
        let known = shared.day.known();
        (known != before, save, known)
    };
    if known.is_err() {
        try_later(leitstand);
    }
    if save {
        save_day(leitstand);
    }
    if changed {
        leitstand.broadcast(cx, &InputKind::Day(known));
    }
}

/// Tries the disk again in a little while.
pub(super) fn try_later(leitstand: &Leitstand) {
    if !std::mem::replace(&mut leitstand.shared.borrow_mut().day.again, true) {
        leitstand
            .back()
            .deliver_after(AGAIN, Delivery::Books(BookNews::DayAgain));
    }
}

pub(super) fn try_again(leitstand: &Leitstand) {
    let (known, quitting) = {
        let mut shared = leitstand.shared.borrow_mut();
        shared.day.again = false;
        (shared.day.known().is_ok(), shared.quitting)
    };
    match (quitting, known) {
        (true, _) => {}
        (false, true) => save_day(leitstand),
        (false, false) => read_day(leitstand, false),
    }
}

/// The account kept in `base`, or why it cannot be read; with `aside`, the time of the user's word, one that cannot be
/// read moves out of the way, which leaves an empty one.
fn read(base: &Path, aside: Option<u64>) -> Result<DailyAccount, Cause> {
    let read = match (store::load_day(base), aside) {
        (Err(error), Some(wall)) => {
            ide_core::diag::report("setting the daily account aside", error);
            store::set_day_aside(base, wall).map(|()| DailyAccount::default())
        }
        (read, _) => read,
    };
    read.map_err(|error| NotRun::DayAccount(error).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_account_is_an_unspent_day_and_a_damaged_one_an_unknown_one() {
        let base = ide_core::testing::scratch("leitstand-day");
        assert_eq!(read(&base, None), Ok(DailyAccount::default()));
        std::fs::write(base.join("day.json"), "{").unwrap();
        let why = read(&base, None).unwrap_err().fault();
        assert!(crate::model::faults::words(&why).contains("ist nicht lesbar"));
        assert!(
            why.detail().contains("cannot be read"),
            "the log keeps no translated words"
        );
        assert!(base.join("day.json").exists(), "only the user's word moves it");
        assert_eq!(read(&base, Some(7)), Ok(DailyAccount::default()));
        assert!(!base.join("day.json").exists());
        assert_eq!(
            std::fs::read_to_string(base.join("day-unreadable-7.json")).unwrap(),
            "{"
        );
    }

    #[test]
    fn a_readable_account_is_not_set_aside() {
        let base = ide_core::testing::scratch("leitstand-day-readable");
        let mut account = DailyAccount::new("2026-12-23".to_string());
        account.add("2026-12-23", Some("anthropic-api"), &Spend::new(2.0, 0, 0.0));
        store::save_day(&base, &account).unwrap();
        assert_eq!(read(&base, Some(7)), Ok(account));
        assert!(base.join("day.json").exists());
    }
}
