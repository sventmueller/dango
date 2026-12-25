//! What became of the question whether an outdated server restarts, on this Mac as on another machine.

/// The stage of the question; it knows no server, timer or window.
#[derive(Debug, Default)]
pub struct Restart {
    stage: Stage,
    looks: u64,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Stage {
    #[default]
    Unasked,
    /// The question shows and has no answer yet.
    Asked,
    /// The user has the server restart once its work is done; `look` is the planned look whether it is.
    Waits { look: Option<u64> },
}

impl Restart {
    /// Whether the question has to show now; it counts as asked from then on.
    pub fn ask(&mut self) -> bool {
        let first = self.stage == Stage::Unasked;
        if first {
            self.stage = Stage::Asked;
        }
        first
    }

    pub fn is_asked(&self) -> bool {
        self.stage == Stage::Asked
    }

    /// The user has the server restart once its work is done.
    pub fn wait(&mut self) {
        if !self.waits() {
            self.stage = Stage::Waits { look: None };
        }
    }

    pub fn waits(&self) -> bool {
        matches!(self.stage, Stage::Waits { .. })
    }

    /// The look to plan now, none where nobody waits or one is planned already.
    pub fn plan_look(&mut self) -> Option<u64> {
        let Stage::Waits { look: look @ None } = &mut self.stage else {
            return None;
        };
        self.looks += 1;
        *look = Some(self.looks);
        *look
    }

    /// The planned `look` is due; whether it is still the one waited for.
    pub fn look_due(&mut self, look: u64) -> bool {
        let due = self.stage == Stage::Waits { look: Some(look) };
        if due {
            self.stage = Stage::Waits { look: None };
        }
        due
    }

    /// The server restarted, or need not any more.
    pub fn over(&mut self) {
        self.stage = Stage::Unasked;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_question_shows_once_until_it_is_over() {
        let mut restart = Restart::default();
        assert!(restart.ask() && restart.is_asked());
        assert!(!restart.ask(), "it shows already");
        assert_eq!(restart.plan_look(), None, "nobody chose to wait yet");
        restart.wait();
        assert!(restart.waits() && !restart.ask(), "it was answered");
        restart.over();
        assert!(restart.ask());
    }

    #[test]
    fn one_look_is_planned_at_a_time_and_the_next_only_after_it_was_due() {
        let mut restart = Restart::default();
        restart.wait();
        let look = restart.plan_look().expect("the first look");
        restart.wait();
        assert_eq!(restart.plan_look(), None, "one is planned");
        assert!(restart.look_due(look));
        assert!(!restart.look_due(look), "it came already");
        assert!(restart.waits() && restart.plan_look().is_some());
    }

    #[test]
    fn a_look_of_an_earlier_wait_does_not_count_for_the_next() {
        let mut restart = Restart::default();
        restart.wait();
        let old = restart.plan_look().unwrap();
        restart.over();
        assert!(!restart.look_due(old));
        restart.wait();
        let new = restart.plan_look().unwrap();
        assert!(!restart.look_due(old) && restart.look_due(new));
    }
}
