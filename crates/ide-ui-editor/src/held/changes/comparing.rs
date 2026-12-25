//! The comparisons of an editor's text with its commit and index: one runs at a time, and what is asked for meanwhile
//! becomes one that follows, as strong as the strongest of them.

use ide_document::{Change, Revision};

use super::Since;

/// How much a comparison reads anew, the weakest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Request {
    Compare,
    Reload,
    Force,
}

/// Where the comparisons stand.
#[derive(Default)]
pub(crate) enum Comparing {
    #[default]
    Idle,
    /// Asked for and not started: one that could not start, or ended without a window to show it.
    Waiting(Request),
    Running {
        request: Request,
        /// The edits since the text it looks at.
        following: Since,
        then: Then,
    },
}

/// What becomes of a running comparison once it ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Then {
    /// Its answer shows.
    Show,
    /// Its answer is dropped, as the editor let go of its marks.
    Drop,
    /// Its answer is dropped for that of the next one.
    Next(Request),
}

impl Comparing {
    /// Asks for a comparison, which takes over what a running or waiting one was to read: a plain comparison may need
    /// the commit that one reads.
    pub(crate) fn ask(&mut self, asked: Request) {
        match self {
            Comparing::Idle => *self = Comparing::Waiting(asked),
            Comparing::Waiting(waiting) => *waiting = asked.max(*waiting),
            Comparing::Running { request, then, .. } => {
                *then = Then::Next(match *then {
                    Then::Show | Then::Drop => asked.max(*request),
                    Then::Next(next) => asked.max(next),
                });
            }
        }
    }

    /// Starts the comparison that waits, of the text at `revision`, unless one runs.
    pub(crate) fn begin(&mut self, revision: Revision) -> Option<Request> {
        let Comparing::Waiting(request) = *self else {
            return None;
        };
        *self = Comparing::Running {
            request,
            following: Since::new(revision),
            then: Then::Show,
        };
        Some(request)
    }

    pub(crate) fn edited(&mut self, change: &Change) {
        if let Comparing::Running { following, .. } = self {
            following.note(change);
        }
    }

    /// The running comparison ends; the edits since its text where its answer shows.
    pub(crate) fn end(&mut self) -> Option<Since> {
        match std::mem::take(self) {
            Comparing::Running { following, then, .. } => match then {
                Then::Show => Some(following),
                Then::Drop => None,
                Then::Next(next) => {
                    *self = Comparing::Waiting(next);
                    None
                }
            },
            other @ (Comparing::Idle | Comparing::Waiting(_)) => {
                *self = other;
                None
            }
        }
    }

    /// The running comparison ends unseen, as its thread did not take it or its editor has no window; it runs again
    /// with the next one.
    pub(crate) fn set_aside(&mut self) {
        if let Comparing::Running { request, then, .. } = self {
            *self = Comparing::Waiting(match *then {
                Then::Show | Then::Drop => *request,
                Then::Next(next) => next,
            });
        }
    }

    /// Nothing is asked for any more, and the answer of a running comparison is dropped.
    pub(crate) fn give_up(&mut self) {
        match self {
            Comparing::Idle => {}
            Comparing::Waiting(_) => *self = Comparing::Idle,
            Comparing::Running { then, .. } => *then = Then::Drop,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(request: Request) -> Comparing {
        let mut comparing = Comparing::default();
        comparing.ask(request);
        assert_eq!(comparing.begin(Revision::FIRST), Some(request));
        comparing
    }

    #[test]
    fn one_comparison_runs_at_a_time_and_its_answer_shows() {
        let mut comparing = running(Request::Compare);
        assert_eq!(comparing.begin(Revision::FIRST), None);
        let following = comparing.end().expect("nothing was asked for since");
        assert!(following.reaching(Revision::FIRST).is_some());
        assert!(matches!(comparing, Comparing::Idle));
        assert!(comparing.end().is_none());
    }

    #[test]
    fn the_strongest_of_what_was_asked_for_meanwhile_follows() {
        let mut comparing = running(Request::Compare);
        for request in [Request::Compare, Request::Force, Request::Reload] {
            comparing.ask(request);
        }
        assert!(comparing.end().is_none(), "a newer answer comes");
        assert_eq!(comparing.begin(Revision::FIRST), Some(Request::Force));
    }

    #[test]
    fn a_plain_comparison_takes_over_the_read_of_the_one_it_replaces() {
        let mut comparing = running(Request::Reload);
        comparing.ask(Request::Compare);
        assert!(comparing.end().is_none());
        assert_eq!(comparing.begin(Revision::FIRST), Some(Request::Reload));
    }

    #[test]
    fn a_comparison_set_aside_waits_with_the_strongest_request() {
        let mut comparing = running(Request::Reload);
        comparing.ask(Request::Compare);
        comparing.set_aside();
        assert!(matches!(comparing, Comparing::Waiting(Request::Reload)));
        comparing.set_aside();
        comparing.ask(Request::Compare);
        assert_eq!(comparing.begin(Revision::FIRST), Some(Request::Reload));
    }

    #[test]
    fn giving_up_drops_what_waits_and_the_answer_of_what_runs() {
        let mut comparing = Comparing::Waiting(Request::Force);
        comparing.give_up();
        assert_eq!(comparing.begin(Revision::FIRST), None);
        let mut comparing = running(Request::Reload);
        comparing.ask(Request::Force);
        comparing.give_up();
        assert!(comparing.end().is_none());
        assert!(matches!(comparing, Comparing::Idle));
        let mut comparing = running(Request::Reload);
        comparing.give_up();
        comparing.ask(Request::Compare);
        assert!(comparing.end().is_none(), "the answer is of the marks let go");
        assert_eq!(comparing.begin(Revision::FIRST), Some(Request::Reload));
    }
}
