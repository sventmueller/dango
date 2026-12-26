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

    /// Whether the agent cuts its stored thread now, while messages wait for the session that starts after it.
    pub fn is_reverting(&self) -> bool {
        self.rewind.reverting
    }

    pub fn set_reverting(&mut self, on: bool) {
        self.rewind.reverting = on;
    }
}
