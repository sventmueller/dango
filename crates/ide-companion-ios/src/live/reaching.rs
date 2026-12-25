//! What is known of the way to a terminal (E505): how it is reached now, how often that failed in a row, and why
//! nothing leads there; `controller` opens the streams and shows what comes of it.

use std::time::Duration;

/// After how many failures in a row a terminal that streamed shows its lines instead.
const TRIES: u32 = 2;
/// The longest pause between two tries.
const LONGEST_PAUSE: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    /// Nobody looks at the terminal, so nothing reaches for it.
    Away,
    /// Nothing yet, or again after the connection broke.
    Joining,
    Live,
    /// The last lines, over iCloud or from a server that streams nothing.
    Lines,
    Ended,
}

/// Why no stream leads to the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Gone {
    /// No server streams it, whatever is tried; `paired` where this iPhone knows the server.
    NoStream { paired: bool },
    /// The server refuses this iPhone for good.
    Refused,
    /// The connection did not come about or broke, which another try may mend.
    Broken,
}

/// What follows a connection that is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Next {
    /// The last lines show in the meantime.
    pub(super) lines: bool,
    /// The pause after which it is tried again.
    pub(super) again: Option<Duration>,
}

#[derive(Debug)]
pub(super) struct Reaching {
    way: Way,
    /// Counts the connections, so one given up is not heard any more.
    round: u64,
    /// How often in a row no connection came about.
    tries: u32,
    /// Something of the terminal showed already.
    shown: bool,
    /// Whether this iPhone is paired with the terminal's server, as far as it is known.
    paired: bool,
    /// Why neither way leads to the terminal now.
    lost: Option<String>,
}

impl Reaching {
    pub(super) fn new() -> Reaching {
        Reaching {
            way: Way::Away,
            round: 0,
            tries: 0,
            shown: false,
            paired: true,
            lost: None,
        }
    }

    pub(super) fn way(&self) -> Way {
        self.way
    }

    pub(super) fn round(&self) -> u64 {
        self.round
    }

    pub(super) fn shown(&self) -> bool {
        self.shown
    }

    pub(super) fn paired(&self) -> bool {
        self.paired
    }

    pub(super) fn lost(&self) -> Option<&str> {
        self.lost.as_deref()
    }

    /// Somebody looks at the terminal: it is reached for from now on.
    pub(super) fn begin(&mut self) {
        match self.way {
            Way::Away => {
                self.way = Way::Joining;
                self.tries = 0;
            }
            Way::Joining | Way::Live | Way::Lines | Way::Ended => {}
        }
    }

    /// Nobody looks any more: the connection there is no longer counts.
    pub(super) fn pause(&mut self) {
        self.round += 1;
        match self.way {
            Way::Ended => {}
            Way::Away | Way::Joining | Way::Live | Way::Lines => self.way = Way::Away,
        }
    }

    /// The number of the connection that is opened now, in place of the one before.
    pub(super) fn connect(&mut self) -> u64 {
        self.round += 1;
        self.round
    }

    /// Whether connection `round` still has not come about, with nothing in its place.
    pub(super) fn waits(&self, round: u64) -> bool {
        self.round == round && self.way == Way::Joining
    }

    /// The terminal streams.
    pub(super) fn joined(&mut self) {
        self.way = Way::Live;
        self.tries = 0;
    }

    /// The terminal is over, or can never be reached.
    pub(super) fn ended(&mut self) {
        self.way = Way::Ended;
    }

    /// Something of the terminal shows.
    pub(super) fn reached(&mut self) {
        self.shown = true;
        self.lost = None;
    }

    /// Neither way leads to the terminal, because of `why`.
    pub(super) fn unreachable(&mut self, why: String) {
        self.lost = Some(why);
    }

    /// The connection is gone, because of `why`.
    pub(super) fn gone(&mut self, why: Gone) -> Next {
        if self.way == Way::Live {
            self.way = Way::Joining;
        }
        self.paired = match why {
            Gone::NoStream { paired } => paired,
            Gone::Refused | Gone::Broken => true,
        };
        match why {
            Gone::NoStream { .. } | Gone::Refused => Next {
                lines: true,
                again: None,
            },
            Gone::Broken => {
                self.tries += 1;
                Next {
                    lines: self.tries >= TRIES || !self.shown,
                    again: Some(Duration::from_secs(u64::from(self.tries.min(LONGEST_PAUSE)))),
                }
            }
        }
    }

    /// The last lines show until the terminal streams; whether they did not already.
    pub(super) fn fall_back(&mut self) -> bool {
        std::mem::replace(&mut self.way, Way::Lines) != Way::Lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn begun() -> Reaching {
        let mut reaching = Reaching::new();
        assert_eq!(reaching.way(), Way::Away);
        reaching.begin();
        assert_eq!(reaching.way(), Way::Joining);
        reaching
    }

    fn seconds(next: Next) -> (bool, Option<u64>) {
        (next.lines, next.again.map(|pause| pause.as_secs()))
    }

    #[test]
    fn a_terminal_that_never_showed_falls_back_at_the_first_failure_and_one_that_did_at_the_second() {
        let mut reaching = begun();
        reaching.connect();
        assert_eq!(seconds(reaching.gone(Gone::Broken)), (true, Some(1)));
        assert!(reaching.fall_back());
        assert!(!reaching.fall_back(), "the lines show already");
        assert_eq!(seconds(reaching.gone(Gone::Broken)), (true, Some(2)));
        assert_eq!(reaching.way(), Way::Lines, "they stay while it is tried again");

        reaching.joined();
        reaching.reached();
        assert!(reaching.shown());
        assert_eq!(seconds(reaching.gone(Gone::Broken)), (false, Some(1)));
        assert_eq!(reaching.way(), Way::Joining);
        assert_eq!(seconds(reaching.gone(Gone::Broken)), (true, Some(2)));
    }

    #[test]
    fn the_pause_between_tries_grows_to_a_limit_and_starts_over_with_a_new_look() {
        let mut reaching = begun();
        let pauses: Vec<_> = (0..7).map(|_| seconds(reaching.gone(Gone::Broken)).1).collect();
        assert_eq!(pauses, [1, 2, 3, 4, 5, 5, 5].map(Some));
        reaching.begin();
        assert_eq!(
            seconds(reaching.gone(Gone::Broken)).1,
            Some(5),
            "it is reached for already"
        );
        reaching.pause();
        reaching.begin();
        assert_eq!(seconds(reaching.gone(Gone::Broken)).1, Some(1));
    }

    #[test]
    fn what_no_try_mends_is_not_tried_again() {
        let mut reaching = begun();
        assert!(reaching.paired());
        assert_eq!(seconds(reaching.gone(Gone::NoStream { paired: false })), (true, None));
        assert!(!reaching.paired());
        assert_eq!(seconds(reaching.gone(Gone::Refused)), (true, None));
        assert!(reaching.paired());
    }

    #[test]
    fn a_connection_given_up_no_longer_counts() {
        let mut reaching = begun();
        let first = reaching.connect();
        assert!(reaching.waits(first));
        let second = reaching.connect();
        assert!(!reaching.waits(first) && reaching.waits(second));
        reaching.pause();
        assert_ne!(reaching.round(), second);
        reaching.begin();
        assert!(!reaching.waits(second));
        let third = reaching.connect();
        reaching.fall_back();
        assert!(!reaching.waits(third), "the lines show in its place");
    }

    #[test]
    fn an_ended_terminal_stays_ended() {
        let mut reaching = begun();
        reaching.ended();
        reaching.pause();
        reaching.begin();
        assert_eq!(reaching.way(), Way::Ended);
    }

    #[test]
    fn why_nothing_leads_there_holds_until_something_shows() {
        let mut reaching = begun();
        reaching.fall_back();
        reaching.unreachable("offline".into());
        reaching.pause();
        reaching.begin();
        assert_eq!(reaching.lost(), Some("offline"));
        assert!(!reaching.shown());
        reaching.reached();
        assert_eq!(reaching.lost(), None);
    }
}
