//! The problem shown above the Git list: what the user did goes before what a refresh could not read.

use crate::text::Problem;

#[derive(Default)]
pub(crate) struct Notice {
    shown: Option<Problem>,
    /// What the last refresh could not read, which goes once one reads it.
    unread: Option<Problem>,
}

impl Notice {
    pub(crate) fn shown(&self) -> Option<&Problem> {
        self.shown.as_ref()
    }

    /// Whether `message` is what shows.
    pub(crate) fn says(&self, message: &str) -> bool {
        self.shown.as_ref().is_some_and(|problem| problem.message == message)
    }

    pub(crate) fn show(&mut self, problem: Option<Problem>) {
        self.shown = problem;
    }

    /// Shows what a refresh could not read, unless a problem of something the user did shows, or takes that away once a
    /// refresh reads everything; whether the shown problem changed.
    pub(crate) fn note_unread(&mut self, problem: Option<Problem>) -> bool {
        let before = std::mem::replace(&mut self.unread, problem);
        if self.shown.is_some() && self.shown != before || self.shown == self.unread {
            return false;
        }
        self.shown.clone_from(&self.unread);
        true
    }

    /// No conflict is left, so a problem about them goes.
    pub(crate) fn conflicts_gone(&mut self) {
        if self.shown.as_ref().is_some_and(|problem| problem.conflicts) {
            self.shown = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_could_not_be_read_shows_until_it_is_and_never_over_what_the_user_did() {
        let mut notice = Notice::default();
        let slow = Problem::plain("too slow");
        assert!(notice.note_unread(Some(slow.clone())));
        assert!(
            !notice.note_unread(Some(slow.clone())),
            "the same reason changes nothing"
        );
        assert!(notice.note_unread(None));
        assert!(notice.shown().is_none());

        notice.show(Some(Problem::plain("push refused")));
        assert!(!notice.note_unread(Some(slow)));
        assert!(!notice.note_unread(None));
        assert!(notice.says("push refused"));
    }

    #[test]
    fn only_a_problem_about_conflicts_goes_with_them() {
        let mut notice = Notice::default();
        notice.show(Some(Problem::plain("push refused")));
        notice.conflicts_gone();
        assert!(notice.says("push refused"));
        notice.show(Some(Problem {
            conflicts: true,
            ..Problem::plain("merge stopped")
        }));
        notice.conflicts_gone();
        assert!(notice.shown().is_none());
    }
}
