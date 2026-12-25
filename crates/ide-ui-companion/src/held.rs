//! What the parts of the companion keep in its state: of the iPhone's commands and who sends them, of the terminals it
//! watches and of the notices.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Instant;

use ide_agent_host::notices::Cycle;
use ide_companion::{COMMAND_LIFETIME_MS, HERE_LIFETIME_MS, Snapshot};
use ide_core::reading::Reading;

use crate::awake::Awake;
use crate::ran::Ran;
use crate::viewers::{Viewers, Want};

/// What this Mac knows of the iPhone's commands and who sends them.
#[derive(Default)]
pub(crate) struct Commands {
    /// The commands taken, so that one read again runs once and is answered as it ended.
    pub(crate) ran: RefCell<Ran>,
    /// Whether a test keeps a lasting command on the calling thread before it runs, where no run loop hands the
    /// disk lane's answer back.
    #[cfg(test)]
    pub(crate) keeps_at_once: Cell<bool>,
    /// When a prompt whose images could not be read is tried again.
    pub(crate) backoff: RefCell<Backoff>,
    /// When the iPhone app was last seen in front or a command last arrived, in milliseconds since 1970.
    pub(crate) seen: Cell<f64>,
    /// When the poll last read the commands, in milliseconds since 1970.
    pub(crate) read: Cell<f64>,
    /// The presence records of the iPhones the last query found, which carry the command each sent last.
    pub(crate) here: RefCell<Vec<String>>,
    /// Whether a read of the presence records is under way.
    pub(crate) hinting: Cell<bool>,
    /// When this Mac last wrote that the app answers, in milliseconds since 1970 (E261).
    pub(crate) alive: Cell<f64>,
    /// When the app launched, in milliseconds since 1970; a presence record's older command is left to the query, as
    /// one carried out before the launch would run again.
    pub(crate) launched: Cell<f64>,
    /// Whether an iPhone wrote a command into an encrypted twin, so that it reads them too and this Mac writes its own
    /// there (E272).
    pub(crate) sealed: Cell<bool>,
    /// The iPhones in front and the sessions they watch (E276, E277).
    pub(crate) viewers: RefCell<Viewers>,
    /// Whether the poll runs, so that turning the link on again starts no second one.
    pub(crate) polling: RefCell<Polling>,
    /// The queries of the commands that wait.
    pub(crate) reading: RefCell<Reading<()>>,
    /// What keeps App Nap from slowing the poll's timers while the iPhone app is in front.
    pub(crate) activity: Awake,
    /// The threads the iPhone's commands opened, by thread id (E417).
    pub(crate) born: RefCell<ide_companion::Born>,
}

impl Commands {
    /// The iPhone command that opened the thread with id `thread`, while the iPhone may still wait for it.
    pub(crate) fn opened_by(&self, thread: &str) -> Option<String> {
        self.born.borrow().command(thread, millis_now())
    }

    /// Whether the iPhone app was in front or sent a command lately, at `now`.
    pub(crate) fn often(&self, now: f64) -> bool {
        now - self.seen.get() < HERE_LIFETIME_MS
    }

    /// Whether an iPhone was in front lately.
    pub(crate) fn in_front(&self) -> bool {
        self.often(millis_now())
    }

    /// Which threads to write now.
    pub(crate) fn want(&self) -> Want {
        self.viewers.borrow().want(millis_now())
    }
}

/// The poll's rounds, of which only the current one goes on.
#[derive(Default)]
pub(crate) struct Polling {
    current: Option<u64>,
    /// Counts the rounds, so that the timer of an ended one never matches a later one.
    rounds: u64,
}

impl Polling {
    /// Starts the poll and names its round; `None` while it runs.
    pub(crate) fn start(&mut self) -> Option<u64> {
        match self.current {
            Some(_) => None,
            None => Some(self.next_round()),
        }
    }

    /// Puts a new round in place of the one that waits for its tick; `None` where the poll does not run.
    pub(crate) fn restart(&mut self) -> Option<u64> {
        self.current.is_some().then(|| self.next_round())
    }

    pub(crate) fn is_current(&self, round: u64) -> bool {
        self.current == Some(round)
    }

    pub(crate) fn stop(&mut self) {
        self.current = None;
    }

    fn next_round(&mut self) -> u64 {
        self.rounds += 1;
        self.current = Some(self.rounds);
        self.rounds
    }
}

pub(crate) fn millis_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64() * 1000.0)
}

/// How long a prompt whose images could not be read waits before the first new try, in milliseconds.
const FIRST_WAIT_MS: f64 = 2_000.0;

/// The longest wait between two tries, in milliseconds.
const LONGEST_WAIT_MS: f64 = 60_000.0;

/// When the prompts whose images could not be read are tried again, by command id: after 2 s, then twice as long
/// each time up to a minute, so a read that keeps failing is not asked for on every look at the commands.
#[derive(Default)]
pub(crate) struct Backoff(HashMap<String, Pause>);

#[derive(Clone, Copy)]
struct Pause {
    /// When the next try may come, in milliseconds since 1970.
    until: f64,
    /// How long the last wait was, in milliseconds.
    last: f64,
}

impl Backoff {
    /// Whether command `id` waits at `now` before its next try.
    pub(crate) fn waits(&self, id: &str, now: f64) -> bool {
        self.0.get(id).is_some_and(|wait| now < wait.until)
    }

    /// Reading the images of command `id` failed at `now`; forgets the waits of commands past their lifetime.
    pub(crate) fn failed(&mut self, id: &str, now: f64) {
        self.0.retain(|_, wait| now - wait.until <= COMMAND_LIFETIME_MS);
        let last = self
            .0
            .get(id)
            .map_or(FIRST_WAIT_MS, |wait| (wait.last * 2.0).min(LONGEST_WAIT_MS));
        self.0.insert(
            id.to_owned(),
            Pause {
                until: now + last,
                last,
            },
        );
    }

    pub(crate) fn forget(&mut self, id: &str) {
        self.0.remove(id);
    }
}

/// The terminals the iPhone watches, by session.
#[derive(Default)]
pub(crate) struct Live {
    pub(crate) watched: RefCell<HashMap<String, Watch>>,
    /// Whether the round of looks runs.
    pub(crate) ticking: Cell<bool>,
}

/// One watched terminal.
pub(crate) struct Watch {
    /// When the watch ends unless the iPhone fetches the terminal again.
    pub(crate) until: Instant,
    /// The hash of the lines last saved; `None` has the next look save them.
    pub(crate) hash: Option<u64>,
    /// A save of the record is under way.
    pub(crate) saving: bool,
}

impl Watch {
    /// Whether lines hashing to `hash` are to be saved now, marking the save as under way if so.
    pub(crate) fn wants(&mut self, hash: u64) -> bool {
        if self.saving || self.hash == Some(hash) {
            return false;
        }
        self.saving = true;
        self.hash = Some(hash);
        true
    }

    /// The save ended; one that failed is tried again with the next look.
    pub(crate) fn saved(&mut self, ok: bool) {
        self.saving = false;
        if !ok {
            self.hash = None;
        }
    }
}

/// What the notices remember between two snapshots.
#[derive(Default)]
pub(crate) struct Notices {
    pub(crate) before: RefCell<Option<Snapshot>>,
    /// How long each agent session works in the cycle that its next finish ends.
    pub(crate) running: RefCell<HashMap<String, Cycle>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_round_of_the_poll_goes_on_also_after_a_stop() {
        let mut polling = Polling::default();
        assert_eq!(polling.restart(), None, "no poll runs");
        let first = polling.start().unwrap();
        assert_eq!(polling.start(), None, "one poll at a time");
        let second = polling.restart().unwrap();
        assert!(!polling.is_current(first) && polling.is_current(second));
        polling.stop();
        assert!(!polling.is_current(second));
        let third = polling.start().unwrap();
        assert!(!polling.is_current(second) && polling.is_current(third));
    }
}
