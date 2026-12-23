//! The daily account across projects (E168) and what is known of it (E508): read once at the start, then kept in memory
//! and written after every change. While it cannot be read nobody knows what the day spent, so the factories start no
//! turn; it is read again every little while, and set aside only when the user goes on without it.

use std::path::Path;
use std::time::Duration;

use ide_factory::InputKind;
use ide_factory::budget::{DailyAccount, Spend};
use ide_factory::checks::Cause;

use super::delivery::{BookNews, Delivery};
use super::not_run::NotRun;
use super::owed::Owed;
use super::{Leitstand, clock, store};
use crate::Host;

/// How long after a failure the account is read or written again.
const AGAIN: Duration = Duration::from_secs(10);

/// The daily account as this app knows it.
#[derive(Debug, Default)]
pub(super) struct Day {
    /// What the day spent; before the kept account was read, only what was spent since this app started.
    account: DailyAccount,
    kept: Kept,
    /// Whether another try is on its way.
    again: bool,
}

/// What became of the account an earlier run kept.
#[derive(Debug, Default)]
enum Kept {
    #[default]
    Unread,
    Failed(Cause),
    Read,
}

impl Day {
    /// What the day spent, or why nobody knows.
    pub(super) fn known(&self) -> Result<DailyAccount, Cause> {
        match &self.kept {
            Kept::Read => Ok(self.account.clone()),
            Kept::Failed(why) => Err(why.clone()),
            Kept::Unread => Err(NotRun::Lost.into()),
        }
    }

    /// Takes in what a read of the kept account gave; whether the account is to be written now. An account that is
    /// known already stands above the disk's.
    fn take_in(&mut self, read: Result<DailyAccount, Cause>, wall: u64) -> bool {
        if matches!(self.kept, Kept::Read) {
            return true;
        }
        match read {
            Ok(kept) => {
                self.roll(wall);
                let since = std::mem::replace(&mut self.account, clock::today(&kept, wall));
                self.account.include(&since);
                self.kept = Kept::Read;
                !since.total().is_zero()
            }
            Err(why) => {
                self.kept = Kept::Failed(why);
                false
            }
        }
    }

    fn add(&mut self, wall: u64, service: Option<&str>, spend: &Spend) {
        self.roll(wall);
        let today = self.account.day().to_string();
        self.account.add(&today, service, spend);
    }

    /// Starts the account afresh once its day is over; whether anything changed.
    pub(super) fn roll(&mut self, wall: u64) -> bool {
        let today = clock::today(&self.account, wall);
        let changed = today != self.account;
        self.account = today;
        changed
    }
}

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

    fn damaged() -> Cause {
        NotRun::DayAccount(std::io::Error::other("damaged")).into()
    }

    fn spent(wall: u64, dollars: f64) -> DailyAccount {
        let mut day = Day::default();
        day.add(wall, Some("anthropic-api"), &Spend::new(dollars, 0, 0.0));
        day.account
    }

    fn dollars(day: &Day) -> f64 {
        day.known().unwrap().total().dollars()
    }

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
        let account = spent(clock::wall_now(), 2.0);
        store::save_day(&base, &account).unwrap();
        assert_eq!(read(&base, Some(7)), Ok(account));
        assert!(base.join("day.json").exists());
    }

    #[test]
    fn what_was_spent_while_the_account_was_unknown_adds_to_it_once_it_reads_again() {
        let wall = clock::wall_now();
        let mut day = Day::default();
        assert!(day.known().is_err(), "nothing was read yet");
        assert!(!day.take_in(Err(damaged()), wall));
        day.add(wall, Some("anthropic-api"), &Spend::new(1.0, 0, 0.0));
        assert_eq!(day.known(), Err(damaged()));
        assert!(day.take_in(Ok(spent(wall, 2.0)), wall), "the sum is written");
        assert_eq!(dollars(&day), 3.0);
        let service = |day: &Day| day.known().unwrap().provider("anthropic-api").map(Spend::dollars);
        assert_eq!(service(&day), Some(3.0));
    }

    #[test]
    fn an_account_in_memory_stands_above_a_file_that_fails_and_is_written_again() {
        let wall = clock::wall_now();
        let mut day = Day::default();
        assert!(!day.take_in(Ok(spent(wall, 2.0)), wall), "the disk has it already");
        assert!(day.take_in(Err(damaged()), wall));
        assert_eq!(dollars(&day), 2.0);
        assert!(day.take_in(Ok(DailyAccount::default()), wall));
        assert_eq!(dollars(&day), 2.0);
    }
}
