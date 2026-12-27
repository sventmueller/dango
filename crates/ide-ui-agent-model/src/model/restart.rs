//! When a session starts again: for what it takes only at its start, and after the agent cut its stored thread.

use ide_thread::Status;

use super::State;
use crate::source::Source;

/// When a session starts again for something it takes only at its start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestartDue {
    Now,
    /// Once the turn that runs ended.
    AfterTurn,
    /// Not for this: no session of the tab's own runs, and the next start takes it.
    Never,
}

impl State {
    /// When the session can start again for something it takes only at its start.
    pub fn restart_due(&self) -> RestartDue {
        match self.run.source {
            Source::Session(_) if self.turn.status != Status::Idle => RestartDue::AfterTurn,
            Source::Session(_) => RestartDue::Now,
            Source::Idle | Source::Starting(_) | Source::Driven(_) => RestartDue::Never,
        }
    }

    /// When the session starts again as its folder is trusted now; `restricted` where it was launched without that
    /// trust. One launched with it goes on, as the news also comes when the disk only answered late, and a restart ends
    /// the commands it runs in the background.
    pub fn trust_due(&self, restricted: bool) -> RestartDue {
        let source = &self.run.source;
        if matches!(source, Source::Driven(_)) {
            return RestartDue::Never;
        }
        let runs = source.is_live() || matches!(source, Source::Starting(_));
        let again = if runs { restricted } else { self.problem.is_some() };
        match (again, runs && self.running()) {
            (false, _) => RestartDue::Never,
            (true, true) => RestartDue::AfterTurn,
            (true, false) => RestartDue::Now,
        }
    }

    /// Whether the agent cuts its stored thread now, while messages wait for the session that starts after it.
    pub fn is_reverting(&self) -> bool {
        self.rewind.reverting
    }

    pub fn set_reverting(&mut self, on: bool) {
        self.rewind.reverting = on;
    }
}
