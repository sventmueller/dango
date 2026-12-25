//! Reading the thread: one read at a time, what each came to, and what shows while there is nothing to show
//! (E411, E417, E419).

use ide_companion::reading::{Outcome, Reads, Tag};
use ide_companion::{Taken, ThreadCopy, ThreadView};
use splat_i18n::t;

use super::listing::Listing;
use crate::feed::Feed;

/// What was read for a [`Start`], with the copy that took it in.
pub(crate) struct Came {
    pub(crate) tag: Tag,
    pub(crate) copy: ThreadCopy,
    /// What the copy made of it, or why nothing was read.
    pub(crate) taken: Result<Taken, Option<String>>,
    /// The whole thread was asked for.
    pub(crate) whole: bool,
}

/// A read to make: the copy goes along to take in what comes off the main thread.
pub(crate) struct Start {
    pub(crate) tag: Tag,
    pub(crate) copy: ThreadCopy,
    pub(crate) whole: bool,
}

/// What a read that ended leads to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Next {
    /// It was asked for another session: read this one afresh.
    Afresh,
    /// The tail did not suffice: read the whole thread.
    Whole,
    /// The thread shows as read, or stays as it is; `again` where another read was asked for meanwhile, which the
    /// caller asks for then.
    Show {
        view: Option<Box<ThreadView>>,
        outcome: Outcome,
        again: bool,
    },
}

/// The read that runs, which a tail that does not suffice keeps running for the whole thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Round {
    #[default]
    Idle,
    /// `again` where another was asked for meanwhile.
    Running { again: bool },
}

#[derive(Debug, Default)]
pub(crate) struct Reading {
    /// What was read of the thread's record, so a read asks only for what changed.
    copy: ThreadCopy,
    /// The generation reads are tagged with and what the last one came to.
    reads: Reads,
    round: Round,
}

impl Reading {
    /// Asks for a read; false while one is under way, after which it is made, since the record may have changed after
    /// that one began.
    pub(crate) fn ask(&mut self) -> bool {
        let runs = self.busy();
        self.round = Round::Running { again: runs };
        !runs
    }

    pub(crate) fn busy(&self) -> bool {
        self.round != Round::Idle
    }

    /// The read to make for `session`: of the tail alone, unless the copy needs the whole thread or `whole` asks for it.
    pub(crate) fn start(&mut self, session: &str, whole: bool) -> Start {
        Start {
            tag: self.reads.begin(session),
            whole: whole || self.copy.needs_whole(),
            copy: std::mem::take(&mut self.copy),
        }
    }

    /// The read could not even be asked for, nor could one that was wanted after it.
    pub(crate) fn unasked(&mut self) {
        self.round = Round::Idle;
        self.reads.ended(Outcome::Unreachable);
    }

    /// Takes in what `came` while the screen shows `session`.
    pub(crate) fn came(&mut self, came: Came, session: &str) -> Next {
        if !self.reads.current(&came.tag, session) {
            self.round = Round::Idle;
            return Next::Afresh;
        }
        self.copy = came.copy;
        let outcome = Outcome::of(came.taken.as_ref().ok());
        let view = match came.taken {
            Ok(Taken::Whole) if !came.whole => return Next::Whole,
            Ok(taken) => {
                self.reads.ended(outcome);
                match taken {
                    Taken::Changed(view) => Some(view),
                    _ => None,
                }
            }
            Err(why) => {
                self.reads.unreached(why);
                None
            }
        };
        let again = std::mem::take(&mut self.round) == Round::Running { again: true };
        Next::Show { view, outcome, again }
    }

    /// The screen shows another session from now on: a read under way no longer counts, nor does what was read.
    pub(crate) fn rebound(&mut self) {
        self.reads.rebound();
        self.copy = ThreadCopy::default();
    }

    /// What shows in place of the history, or nothing where rows show; `catching_up` while the thread may still be
    /// written, `direct_only` for a thread iCloud does not carry.
    pub(crate) fn behind(
        &self,
        feed: &Feed,
        listing: &Listing,
        rows: bool,
        catching_up: bool,
        direct_only: bool,
    ) -> Behind {
        let outcome = self.reads.outcome();
        let unknown = matches!(outcome, Outcome::Pending | Outcome::Missing | Outcome::Current);
        let empty = feed.view().is_none() && !rows;
        let tab = (listing.blank()).filter(|_| empty && (feed.loaded() || listing.closed()));
        if let Some(blank) = tab {
            return Behind::Blank(blank);
        }
        if !feed.loaded() || (feed.view().is_none() && catching_up && unknown) {
            return Behind::Loading;
        }
        if !empty {
            return Behind::Nothing;
        }
        Behind::Blank(self.blank(outcome, direct_only))
    }

    fn blank(&self, outcome: Outcome, direct_only: bool) -> Blank {
        match outcome {
            Outcome::Unreachable => Blank {
                symbol: if direct_only { "server.rack" } else { "icloud.slash" },
                text: t("Nicht erreichbar"),
                more: (self.reads.why())
                    .unwrap_or_else(|| t("Der Verlauf ließ sich weder direkt noch über iCloud lesen."))
                    .to_owned(),
            },
            Outcome::Unreadable => Blank {
                symbol: "exclamationmark.bubble",
                text: t("Verlauf nicht lesbar"),
                more: t("Diese Version der App kann ihn nicht lesen. Aktualisiere die App.").to_owned(),
            },
            Outcome::Pending | Outcome::Current | Outcome::Missing | Outcome::Older => Blank {
                symbol: "bubble.left.and.bubble.right",
                text: t("Kein Verlauf"),
                more: String::new(),
            },
        }
    }
}

/// What the table shows behind its rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Behind {
    Nothing,
    Loading,
    Blank(Blank),
}

/// Why there is no history: a symbol, a text and the line under it, which may be empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Blank {
    pub(crate) symbol: &'static str,
    pub(crate) text: &'static str,
    pub(crate) more: String,
}

/// Why the last view that shows may no longer be the thread's, for the footer under it.
pub(crate) fn reason(outcome: Outcome) -> Option<&'static str> {
    match outcome {
        Outcome::Unreachable => Some(t("Nicht erreichbar")),
        Outcome::Unreadable => Some(t("Verlauf nicht lesbar")),
        Outcome::Pending | Outcome::Current | Outcome::Missing | Outcome::Older => None,
    }
}

#[cfg(test)]
mod tests {
    use ide_companion::Status;

    use super::super::samples::{feed, view};
    use super::*;

    fn read(reading: &mut Reading, session: &str, taken: Result<Taken, Option<String>>, whole: bool) -> Next {
        let start = reading.start(session, whole);
        reading.came(
            Came {
                tag: start.tag,
                copy: start.copy,
                taken,
                whole,
            },
            session,
        )
    }

    fn shown(outcome: Outcome, again: bool) -> Next {
        Next::Show {
            view: None,
            outcome,
            again,
        }
    }

    fn behind(reading: &Reading, feed: &Feed) -> Behind {
        reading.behind(feed, &Listing::default(), false, false, false)
    }

    fn symbol(behind: Behind) -> &'static str {
        match behind {
            Behind::Blank(blank) => blank.symbol,
            other => panic!("no blank: {other:?}"),
        }
    }

    #[test]
    fn a_read_asked_for_while_one_runs_is_made_once_after_it() {
        let mut reading = Reading::default();
        assert!(reading.ask());
        assert!(!reading.ask() && !reading.ask());
        assert_eq!(
            read(&mut reading, "s", Ok(Taken::Unchanged), true),
            shown(Outcome::Current, true)
        );
        assert!(!reading.busy());
        assert!(reading.ask());
        assert_eq!(
            read(&mut reading, "s", Ok(Taken::Unchanged), true),
            shown(Outcome::Current, false)
        );
    }

    #[test]
    fn a_tail_that_does_not_fit_leads_to_one_read_of_the_whole() {
        let mut reading = Reading::default();
        reading.ask();
        reading.ask();
        assert_eq!(read(&mut reading, "s", Ok(Taken::Whole), false), Next::Whole);
        assert!(reading.busy(), "the read goes on");
        assert_eq!(
            read(&mut reading, "s", Ok(Taken::Whole), true),
            shown(Outcome::Pending, true),
            "never in a circle, and what was asked for during the tail still follows"
        );
        assert!(!reading.busy());
    }

    #[test]
    fn what_was_read_before_the_session_changed_is_dropped() {
        let mut reading = Reading::default();
        reading.ask();
        reading.ask();
        let start = reading.start("s", false);
        reading.rebound();
        let came = Came {
            tag: start.tag,
            copy: start.copy,
            taken: Ok(Taken::Changed(Box::new(view(Status::Idle, Vec::new())))),
            whole: true,
        };
        assert_eq!(reading.came(came, "s2"), Next::Afresh);
        assert!(!reading.busy());
        assert!(reading.ask());
        assert_eq!(
            read(&mut reading, "s2", Ok(Taken::Unchanged), true),
            shown(Outcome::Current, false),
            "the fresh read is the one asked for before"
        );
    }

    #[test]
    fn a_failed_read_keeps_what_shows_and_says_why() {
        let mut reading = Reading::default();
        let mut feed = Feed::default();
        assert_eq!(behind(&reading, &feed), Behind::Loading, "nothing was read yet");
        let next = read(&mut reading, "s", Err(Some("Kein Netz.".into())), true);
        assert_eq!(next, shown(Outcome::Unreachable, false));
        feed.show(None, 0.0);
        let Behind::Blank(blank) = behind(&reading, &feed) else {
            panic!("the reason shows");
        };
        assert_eq!((blank.symbol, blank.more.as_str()), ("icloud.slash", "Kein Netz."));
        assert_eq!(
            symbol(reading.behind(&feed, &Listing::default(), false, true, true)),
            "server.rack",
            "a failure shows even while the thread catches up"
        );
        assert_eq!(reason(Outcome::Unreachable), Some("Nicht erreichbar"));
    }

    #[test]
    fn a_read_that_could_not_be_asked_for_frees_the_next() {
        let mut reading = Reading::default();
        reading.ask();
        reading.unasked();
        assert!(!reading.busy() && reading.ask());
        let mut feed = Feed::default();
        feed.show(None, 0.0);
        assert_eq!(symbol(behind(&reading, &feed)), "icloud.slash");
    }

    #[test]
    fn a_whole_read_that_could_not_be_asked_for_leaves_no_second_read_behind() {
        let mut reading = Reading::default();
        reading.ask();
        reading.ask();
        assert_eq!(read(&mut reading, "s", Ok(Taken::Whole), false), Next::Whole);
        reading.unasked();
        assert!(reading.ask());
        assert_eq!(
            read(&mut reading, "s", Ok(Taken::Unchanged), true),
            shown(Outcome::Current, false),
            "this read began after the one asked for"
        );
    }

    #[test]
    fn a_thread_without_a_record_shows_as_empty_only_once_it_had_time_to_be_written() {
        let mut reading = Reading::default();
        let mut feed = Feed::default();
        read(&mut reading, "s", Ok(Taken::Missing), true);
        feed.show(None, 0.0);
        assert_eq!(
            reading.behind(&feed, &Listing::default(), false, true, false),
            Behind::Loading
        );
        assert_eq!(symbol(behind(&reading, &feed)), "bubble.left.and.bubble.right");
        read(&mut reading, "s", Ok(Taken::Unreadable), true);
        assert_eq!(symbol(behind(&reading, &feed)), "exclamationmark.bubble");
        assert_eq!(
            reading.behind(&feed, &Listing::default(), true, false, false),
            Behind::Nothing,
            "a prompt that waits shows"
        );
    }

    #[test]
    fn a_thread_that_was_read_shows_without_anything_behind_it() {
        let feed = feed(view(Status::Idle, Vec::new()));
        assert_eq!(behind(&Reading::default(), &feed), Behind::Nothing);
    }
}
