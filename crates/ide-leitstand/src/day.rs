//! The daily account across projects (E168) and what is known of it (E508). While it cannot be read nobody knows what
//! the day spent, so the factories start no turn.

use ide_factory::budget::{DailyAccount, Spend};
use ide_factory::checks::Cause;

use super::clock;
use super::not_run::NotRun;

/// The daily account as this app knows it.
#[derive(Debug, Default)]
pub(super) struct Day {
    /// What the day spent; before the kept account was read, only what was spent since this app started.
    account: DailyAccount,
    kept: Kept,
    /// Whether another try is on its way.
    pub(super) again: bool,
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
    pub(super) fn take_in(&mut self, read: Result<DailyAccount, Cause>, wall: u64) -> bool {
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

    pub(super) fn add(&mut self, wall: u64, service: Option<&str>, spend: &Spend) {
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
