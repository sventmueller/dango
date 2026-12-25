//! What a tab without a running session rests on: what became of the session it ran, and what its next start waits for.

use ide_process::ProcessId;

use crate::Sleeper;

/// How a tab rests. The two are apart, as a lost session may wait to start, and where a start is refused for want of
/// trust it waits no more but stays lost.
#[derive(Debug, Default)]
pub struct Resting {
    left: Left,
    start: Start,
}

/// What became of the session the tab ran, until the next one starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Left {
    #[default]
    Nothing,
    /// The tab ended its idle CLI, whose process may still run.
    Parked(ProcessId),
    /// The tab ended its resting session in the server, which has no process here (E291).
    Released,
    /// The server no longer runs the session, as after it started again (F1).
    Lost,
}

/// Whether the tab waits to start its session until it comes to the front or gets a prompt.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Start {
    #[default]
    Free,
    Deferred,
    /// It waits as well, on the session that sleeps in its server (E453).
    Asleep(Sleeper),
}

impl Resting {
    /// The tab ended its CLI, which runs as `process` until it is gone.
    pub fn park(&mut self, process: ProcessId) {
        self.left = Left::Parked(process);
    }

    /// The server ended the tab's resting session.
    pub fn release(&mut self) {
        self.left = Left::Released;
    }

    /// The server lost the tab's session.
    pub fn lose(&mut self) {
        self.left = Left::Lost;
    }

    /// The session starts only once the tab comes to the front or gets a prompt.
    pub fn defer(&mut self) {
        match self.start {
            Start::Free => self.start = Start::Deferred,
            Start::Deferred | Start::Asleep(_) => {}
        }
    }

    /// The tab rests on `sleeper`, which its server keeps asleep.
    pub fn fall_asleep(&mut self, sleeper: Sleeper) {
        self.start = Start::Asleep(sleeper);
    }

    /// The session the tab rests on is gone, or the tab leaves it: it waits to start one; the session, if there was one.
    pub fn leave_sleeper(&mut self) -> Option<Sleeper> {
        match std::mem::take(&mut self.start) {
            Start::Asleep(sleeper) => {
                self.start = Start::Deferred;
                Some(sleeper)
            }
            start @ (Start::Free | Start::Deferred) => {
                self.start = start;
                None
            }
        }
    }

    /// The session is to start, which may still be refused.
    pub fn start_asked(&mut self) {
        self.start = Start::Free;
    }

    /// The session starts, so the one before is forgotten.
    pub fn started(&mut self) {
        self.left = Left::Nothing;
    }

    /// Whether the tab waits to come to the front or for a prompt, also while it rests on a sleeping session.
    pub fn is_deferred(&self) -> bool {
        match self.start {
            Start::Free => false,
            Start::Deferred | Start::Asleep(_) => true,
        }
    }

    /// The process of the CLI the tab ended.
    pub fn process(&self) -> Option<ProcessId> {
        match self.left {
            Left::Parked(process) => Some(process),
            Left::Nothing | Left::Released | Left::Lost => None,
        }
    }

    /// Whether the server ended or lost the session the tab ran.
    pub fn is_released(&self) -> bool {
        match self.left {
            Left::Nothing | Left::Parked(_) => false,
            Left::Released | Left::Lost => true,
        }
    }

    pub fn is_lost(&self) -> bool {
        self.left == Left::Lost
    }

    /// Whether the session the tab ran is gone while its conversation goes on with the next start.
    pub fn is_parked(&self) -> bool {
        self.left != Left::Nothing
    }

    /// The session the tab rests on.
    pub fn sleeper(&self) -> Option<&Sleeper> {
        match &self.start {
            Start::Free | Start::Deferred => None,
            Start::Asleep(sleeper) => Some(sleeper),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sleeper() -> Sleeper {
        Sleeper {
            server: None,
            resume: "resting".into(),
        }
    }

    #[test]
    fn a_tab_that_never_ran_waits_only_once_it_is_deferred() {
        let mut resting = Resting::default();
        assert!(!resting.is_deferred() && !resting.is_parked());
        resting.defer();
        assert!(resting.is_deferred() && !resting.is_parked());
        resting.start_asked();
        assert!(!resting.is_deferred());
    }

    #[test]
    fn a_tab_asleep_waits_as_a_deferred_one_and_goes_on_waiting_without_its_sleeper() {
        let mut resting = Resting::default();
        resting.fall_asleep(sleeper());
        resting.defer();
        assert_eq!(resting.sleeper(), Some(&sleeper()), "it waits already");
        assert!(resting.is_deferred());
        assert_eq!(resting.leave_sleeper(), Some(sleeper()));
        assert!(resting.is_deferred() && resting.sleeper().is_none());
        assert_eq!(resting.leave_sleeper(), None);
        resting.fall_asleep(sleeper());
        resting.start_asked();
        assert!(!resting.is_deferred() && resting.sleeper().is_none());
        assert_eq!(resting.leave_sleeper(), None);
        assert!(!resting.is_deferred(), "a tab that starts waits for nothing");
    }

    #[test]
    fn a_refused_start_waits_no_more_but_keeps_what_became_of_the_session() {
        let mut lost = Resting::default();
        lost.lose();
        lost.defer();
        lost.start_asked();
        assert!(lost.is_lost() && lost.is_released() && lost.is_parked() && !lost.is_deferred());
        let mut parked = Resting::default();
        parked.park(ProcessId(7));
        parked.start_asked();
        assert_eq!(parked.process(), Some(ProcessId(7)));
        assert!(parked.is_parked() && !parked.is_released());
        for mut resting in [lost, parked] {
            resting.started();
            assert!(!resting.is_parked() && !resting.is_lost() && resting.process().is_none());
        }
    }

    #[test]
    fn a_lost_session_may_sleep_in_the_server_that_runs_again() {
        let mut resting = Resting::default();
        resting.lose();
        resting.defer();
        resting.fall_asleep(sleeper());
        assert!(resting.is_lost() && resting.sleeper().is_some());
        resting.leave_sleeper();
        assert!(resting.is_lost() && resting.is_deferred());
    }

    #[test]
    fn a_released_session_is_not_a_lost_one() {
        let mut resting = Resting::default();
        resting.release();
        assert!(resting.is_released() && resting.is_parked() && !resting.is_lost());
    }
}
