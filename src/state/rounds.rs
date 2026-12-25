//! The rounds of the settings sync, one at a time: each reads the synced folder and then writes what it decided. What a
//! folder says that the user left meanwhile, or while the sync is off, counts for nothing (E524).

use std::path::PathBuf;

use ide_ui_common::reading::{Ended, Reading, Ticket};

/// What a round reads: the synced folder, or `None` while the sync is off.
pub(crate) type Source = Option<PathBuf>;

#[derive(Default)]
pub(crate) struct Rounds {
    /// Counts the requests for a round, so that a burst of changes makes one.
    asked: u64,
    reading: Reading<Source>,
    writing: Writing,
}

/// Whether what a round decided is being written, which nothing gives up halfway.
#[derive(Default, PartialEq, Eq)]
enum Writing {
    #[default]
    Nothing,
    /// It is, and `again` once another round was asked for since this one began.
    Runs { again: bool },
}

/// How a round ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Over {
    /// Its folder is still the synced one, so what became of it is what the sync shows.
    pub(crate) counts: bool,
    /// Another round was asked for meanwhile.
    pub(crate) again: bool,
}

impl Rounds {
    /// A change asks for a round once things rest: the number of the request.
    pub(crate) fn ask(&mut self) -> u64 {
        self.asked += 1;
        self.asked
    }

    /// Whether no change followed request `asked`.
    pub(crate) fn rests(&self, asked: u64) -> bool {
        self.asked == asked
    }

    /// Starts a round that reads `source`, or `None` where one runs, which another then follows, or the sync is off.
    pub(crate) fn begin(&mut self, source: Source) -> Option<Ticket<Source>> {
        self.reading.point_at(source);
        self.reading.source().as_ref()?;
        if let Writing::Runs { again } = &mut self.writing {
            *again = true;
            return None;
        }
        self.reading.begin()
    }

    /// The round `ticket` read its folder, while `source` is what is synced now: whether what it decided counts, which
    /// is written until [`Rounds::over`].
    pub(crate) fn decided(&mut self, ticket: &Ticket<Source>, source: Source) -> bool {
        self.reading.point_at(source);
        let Ended::Current { again } = self.reading.end(ticket) else {
            return false;
        };
        self.writing = Writing::Runs { again };
        true
    }

    /// The round `ticket`, which counted, is over, while `source` is what is synced now.
    pub(crate) fn over(&mut self, ticket: &Ticket<Source>, source: &Source) -> Over {
        let written = std::mem::take(&mut self.writing);
        Over {
            counts: ticket.source() == source,
            again: written == Writing::Runs { again: true },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(folder: &str) -> Source {
        Some(PathBuf::from(folder))
    }

    #[test]
    fn only_the_last_request_of_a_burst_makes_a_round() {
        let mut rounds = Rounds::default();
        let first = rounds.ask();
        let last = rounds.ask();
        assert!(!rounds.rests(first));
        assert!(rounds.rests(last));
    }

    #[test]
    fn what_changed_while_a_round_read_or_wrote_makes_one_more() {
        let mut rounds = Rounds::default();
        let round = rounds.begin(at("/a")).unwrap();
        assert!(rounds.begin(at("/a")).is_none(), "one runs");
        assert!(rounds.decided(&round, at("/a")));
        assert!(rounds.begin(at("/a")).is_none(), "it writes");
        let over = rounds.over(&round, &at("/a"));
        assert_eq!(
            over,
            Over {
                counts: true,
                again: true
            }
        );
        let next = rounds.begin(at("/a")).unwrap();
        assert!(rounds.decided(&next, at("/a")));
        assert!(!rounds.over(&next, &at("/a")).again);
    }

    #[test]
    fn what_a_round_read_counts_for_nothing_once_the_sync_is_off() {
        let mut rounds = Rounds::default();
        let round = rounds.begin(at("/a")).unwrap();
        assert!(!rounds.decided(&round, None));
        assert!(rounds.begin(None).is_none());
        assert!(
            rounds.begin(at("/a")).is_some(),
            "it is no hindrance once the sync is on again"
        );
        assert!(!rounds.decided(&round, at("/a")), "nor does it end the round that runs");
    }

    #[test]
    fn a_round_of_a_folder_left_while_it_writes_does_not_say_how_the_new_one_is() {
        let mut rounds = Rounds::default();
        let round = rounds.begin(at("/a")).unwrap();
        assert!(rounds.decided(&round, at("/a")));
        assert!(
            rounds.begin(at("/b")).is_none(),
            "the write of the old folder ends first"
        );
        let over = rounds.over(&round, &at("/b"));
        assert_eq!(
            over,
            Over {
                counts: false,
                again: true
            }
        );
        assert_eq!(rounds.begin(at("/b")).unwrap().source(), &at("/b"));
    }
}
