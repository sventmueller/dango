//! Where a copy stands between its connection, its rounds and the user's answers, as far as no disk and no server is
//! needed to say.

use std::collections::BTreeSet;

use super::{Platform, Report};
use crate::manifest::Identity;
use crate::scripts::{Flavour, Listing};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Probed {
    pub(super) flavour: Flavour,
    pub(super) platform: Platform,
}

/// How far the connection leads.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Way {
    #[default]
    Closed,
    /// It is open, and what the probe of it found, once it did.
    Open(Option<Probed>),
    /// It reaches another server or folder than the copy is of, and nothing happens until the user answers or it opens
    /// anew.
    Asks(Identity),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Rounds {
    #[default]
    Idle,
    Running {
        /// Another one follows.
        again: bool,
    },
}

/// The user's yes to programs running there, until a round notes it in the manifest.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Yes {
    #[default]
    None,
    /// For whomever the copy is of, given before the connection told who that is.
    Unnamed,
    For(Identity),
}

#[derive(Default)]
pub(super) struct Control {
    way: Way,
    rounds: Rounds,
    yes: Yes,
    /// Whom the copy followed last in this run of the app.
    reached: Option<Identity>,
    /// Whether programs may run at `reached`; `None` while nobody can say whom the connection reaches.
    runs_there: Option<bool>,
    /// The new identity the user confirmed, from which a round that reaches it starts the copy anew.
    confirmed: Option<Identity>,
    pub(super) allow_deletions: bool,
    /// How to list, where a test chose it; otherwise `Listing::Git` once programs may run there.
    pub(super) listing: Option<Listing>,
    /// Paths of the copy that someone else changed, to be set right.
    pub(super) repair: BTreeSet<String>,
    /// What was reported last, so the same report does not come with every round.
    reported: Vec<Report>,
    /// A test keeps rounds from starting while the copy still takes writes.
    #[cfg(test)]
    pub(super) held: bool,
}

/// What the identity a probe found means for the copy.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Stranger {
    Ask,
    /// The user confirmed it already, and the next round follows it.
    Confirmed,
    /// The connection closed meanwhile, so the next one finds out anew.
    Late,
}

impl Control {
    /// The connection opened: whom it reaches is to be found out.
    pub(super) fn open(&mut self) {
        self.way = Way::Open(None);
    }

    pub(super) fn close(&mut self) {
        self.way = Way::Closed;
    }

    pub(super) fn is_closed(&self) -> bool {
        self.way == Way::Closed
    }

    /// Whether the user's answer about whom the connection reaches is due.
    pub(super) fn asks(&self) -> bool {
        matches!(self.way, Way::Asks(_))
    }

    pub(super) fn probed(&self) -> Option<&Probed> {
        match &self.way {
            Way::Open(probed) => probed.as_ref(),
            Way::Closed | Way::Asks(_) => None,
        }
    }

    pub(super) fn runs_there(&self) -> Option<bool> {
        self.runs_there
    }

    pub(super) fn is_running(&self) -> bool {
        self.rounds != Rounds::Idle
    }

    fn takes_rounds(&self) -> bool {
        #[cfg(test)]
        if self.held {
            return false;
        }
        matches!(self.way, Way::Open(_))
    }

    /// Whether the caller starts a round now; while one runs, another follows it instead.
    pub(super) fn begin(&mut self) -> bool {
        if !self.takes_rounds() {
            return false;
        }
        let starts = self.rounds == Rounds::Idle;
        self.rounds = Rounds::Running { again: !starts };
        starts
    }

    /// Has another round follow the one that runs.
    pub(super) fn once_more(&mut self) {
        if let Rounds::Running { again } = &mut self.rounds {
            *again = true;
        }
    }

    /// The round that runs is over; whether another follows at once.
    pub(super) fn end(&mut self) -> bool {
        let goes_on = self.rounds == Rounds::Running { again: true } && self.takes_rounds();
        self.rounds = match goes_on {
            true => Rounds::Running { again: false },
            false => Rounds::Idle,
        };
        goes_on
    }

    /// The rounds could not start.
    pub(super) fn unstarted(&mut self) {
        self.rounds = Rounds::Idle;
    }

    /// The user lets programs run at the server and folder the copy is of.
    pub(super) fn allow_running(&mut self) {
        self.yes = match &self.reached {
            Some(reached) => Yes::For(reached.clone()),
            None => Yes::Unnamed,
        };
        if self.runs_there.is_some() {
            self.runs_there = Some(true);
        }
    }

    /// Whether a yes of the user is still to be noted.
    pub(super) fn has_yes(&self) -> bool {
        self.yes != Yes::None
    }

    /// Takes the user's yes; whether it was one for `identity`.
    pub(super) fn take_yes(&mut self, identity: &Identity) -> bool {
        match std::mem::take(&mut self.yes) {
            Yes::None => false,
            Yes::Unnamed => true,
            Yes::For(asked) => asked == *identity,
        }
    }

    /// The copy follows `identity`, where programs may run if `runs`.
    pub(super) fn follows(&mut self, identity: &Identity, runs: bool) {
        self.reached = Some(identity.clone());
        self.runs_there = Some(runs);
    }

    /// The probe of the connection to the identity the copy is of found `probed`.
    pub(super) fn found(&mut self, probed: Probed) {
        if let Way::Open(known) = &mut self.way {
            *known = Some(probed);
        }
        self.confirmed = None;
        self.forget_question();
    }

    /// The connection reaches `identity`, which the copy is not of; nothing runs there from now on.
    pub(super) fn stranger(&mut self, identity: &Identity) -> Stranger {
        self.runs_there = None;
        if self.yes == Yes::Unnamed {
            self.yes = Yes::None;
        }
        if self.confirmed.as_ref() == Some(identity) {
            return Stranger::Confirmed;
        }
        match self.way {
            Way::Closed => Stranger::Late,
            Way::Open(_) | Way::Asks(_) => {
                self.way = Way::Asks(identity.clone());
                Stranger::Ask
            }
        }
    }

    /// The user wants the copy to follow `identity`.
    pub(super) fn accept(&mut self, identity: &Identity) {
        self.confirmed = Some(identity.clone());
        if self.way == Way::Asks(identity.clone()) {
            self.way = Way::Open(None);
        }
    }

    /// Whether the user confirmed `identity`; it counts until the copy is of it, so that a probe beside the round that
    /// starts the copy anew does not ask again.
    pub(super) fn is_confirmed(&self, identity: &Identity) -> bool {
        self.confirmed.as_ref() == Some(identity)
    }

    /// Has the next connection to another identity ask again, even about the one asked about last.
    pub(super) fn forget_question(&mut self) {
        self.reported
            .retain(|report| !matches!(report, Report::IdentityChanged { .. }));
    }

    /// Has the next round that git's lock holds back tell so again.
    pub(super) fn forget_lock(&mut self) {
        self.reported
            .retain(|report| *report != Report::Held(super::Hold::Locked));
    }

    /// Has the next round that finds the folder there empty tell so again.
    pub(super) fn forget_empty(&mut self) {
        self.reported
            .retain(|report| *report != Report::Held(super::Hold::Empty));
    }

    /// Has the next round that would delete a mass of files ask again, even about as many.
    pub(super) fn forget_deletions(&mut self) {
        self.reported
            .retain(|report| !matches!(report, Report::Held(super::Hold::Deletions(_))));
    }

    /// Notes `report`; whether it is news, rather than what the last report of its kind said.
    pub(super) fn is_news(&mut self, report: &Report) -> bool {
        let kind = std::mem::discriminant(report);
        let same = self.reported.contains(report);
        self.reported.retain(|old| std::mem::discriminant(old) != kind);
        self.reported.push(report.clone());
        !same || matches!(report, Report::Synced { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(host: &str) -> Identity {
        Identity {
            host: host.into(),
            folder: "/w".into(),
        }
    }

    fn probed() -> Probed {
        Probed {
            flavour: Flavour::Gnu,
            platform: Platform {
                system: "Linux".into(),
                machine: "x86_64".into(),
            },
        }
    }

    fn following(identity: &Identity, runs: bool) -> Control {
        let mut control = Control::default();
        control.open();
        control.follows(identity, runs);
        control.found(probed());
        control
    }

    #[test]
    fn rounds_run_one_at_a_time_and_only_over_an_open_connection() {
        let mut control = Control::default();
        assert!(!control.begin(), "closed");
        control.open();
        assert!(control.begin());
        assert!(!control.begin(), "one runs");
        assert!(control.end(), "another was asked for");
        assert!(!control.end());
        assert!(!control.is_running());
        assert!(control.begin());
        control.once_more();
        control.close();
        assert!(!control.end(), "nothing follows once the connection closed");
        assert!(!control.is_running());
    }

    #[test]
    fn a_new_connection_ends_the_wait_for_an_answer() {
        let mut control = following(&at("a"), true);
        control.open();
        assert_eq!(control.stranger(&at("b")), Stranger::Ask);
        assert!(control.asks() && !control.begin());
        assert_eq!(control.runs_there(), None, "the yes was for the other server");
        control.close();
        control.open();
        assert!(control.begin(), "whom it reaches is found out anew");
        control.follows(&at("a"), true);
        control.found(probed());
        assert!(control.probed().is_some() && control.runs_there() == Some(true));
    }

    #[test]
    fn a_confirmation_counts_for_the_identity_the_user_was_asked_about() {
        let mut control = following(&at("a"), false);
        control.open();
        control.stranger(&at("b"));
        control.close();
        control.accept(&at("b"));
        assert!(!control.begin(), "still closed");
        control.open();
        assert_eq!(control.stranger(&at("c")), Stranger::Ask);
        control.accept(&at("b"));
        assert!(control.asks(), "the question is about another one by now");
        assert!(!control.is_confirmed(&at("c")));
        control.open();
        assert_eq!(control.stranger(&at("b")), Stranger::Confirmed);
        assert!(control.is_confirmed(&at("b")));
        assert_eq!(
            control.stranger(&at("b")),
            Stranger::Confirmed,
            "a probe beside the round"
        );
        assert!(!control.asks());
        control.found(probed());
        assert!(!control.is_confirmed(&at("b")), "the copy is of it now");
    }

    #[test]
    fn a_yes_to_running_programs_never_moves_on_to_another_server() {
        let mut control = following(&at("a"), false);
        control.close();
        control.allow_running();
        control.open();
        control.stranger(&at("b"));
        assert!(!control.take_yes(&at("b")));

        let mut fresh = Control::default();
        fresh.allow_running();
        fresh.open();
        fresh.stranger(&at("b"));
        assert!(!fresh.take_yes(&at("b")), "it was for whom the copy is of");

        let mut back = following(&at("a"), false);
        back.close();
        back.allow_running();
        back.open();
        back.stranger(&at("b"));
        back.open();
        assert!(back.take_yes(&at("a")));
    }

    #[test]
    fn a_probe_that_ends_after_the_connection_closed_leaves_it_closed() {
        let mut control = Control::default();
        control.open();
        control.close();
        control.found(probed());
        assert!(control.is_closed() && control.probed().is_none());
        assert_eq!(control.stranger(&at("b")), Stranger::Late);
    }

    #[test]
    fn a_question_is_put_once_until_it_was_declined_or_its_server_was_reached_again() {
        let mut control = Control::default();
        let question = Report::IdentityChanged {
            was: at("a"),
            now: at("b"),
        };
        assert!(control.is_news(&question));
        assert!(!control.is_news(&question));
        control.forget_question();
        assert!(control.is_news(&question));
        control.found(probed());
        assert!(control.is_news(&question));
    }
}
