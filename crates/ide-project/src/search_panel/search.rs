//! The search on show: what it looks for and how far it is.

use super::Outcome;
use crate::{Cancel, SearchOptions};

pub(super) struct Search {
    pub(super) options: SearchOptions,
    stage: Stage,
    /// Something changed while the run was under way, so another follows once it ends.
    again: bool,
}

enum Stage {
    Running {
        /// None until its thread went off, and once it was told to stop.
        cancel: Option<Cancel>,
        /// It replaces the matches on show when it ends, instead of showing its own as they come.
        quiet: bool,
        /// How the search before it for the same options ended, which holds until this one does.
        before: Option<Outcome>,
    },
    /// It did not come to an end, so what shows may be a part; it goes on with the next search again.
    Halted,
    Ended(Outcome),
}

impl Search {
    /// A search that starts, with nothing on show yet.
    pub(super) fn new(options: SearchOptions) -> Search {
        Search {
            options,
            stage: Stage::Running {
                cancel: None,
                quiet: false,
                before: None,
            },
            again: false,
        }
    }

    pub(super) fn running(&self) -> bool {
        matches!(self.stage, Stage::Running { .. })
    }

    /// The outcome that holds for the matches on show.
    pub(super) fn outcome(&self) -> Option<&Outcome> {
        match &self.stage {
            Stage::Running { before, .. } => before.as_ref(),
            Stage::Halted => None,
            Stage::Ended(outcome) => Some(outcome),
        }
    }

    /// Its thread went off and ends early with `cancel`.
    pub(super) fn spawned(&mut self, with: Cancel, progressive: bool) {
        match &mut self.stage {
            Stage::Running { cancel, quiet, .. } => {
                *cancel = Some(with);
                *quiet = !progressive;
            }
            Stage::Halted | Stage::Ended(_) => with.cancel(),
        }
    }

    /// Has another run follow the one whose thread is at work; whether one is.
    pub(super) fn follow(&mut self) -> bool {
        self.again = matches!(self.stage, Stage::Running { cancel: Some(_), .. });
        self.again
    }

    /// Whether the run that ended is to be followed by another, once.
    pub(super) fn take_follow(&mut self) -> bool {
        !self.running() && std::mem::take(&mut self.again)
    }

    /// Tells its thread to stop, whose end may still come; no other run follows it.
    pub(super) fn stop(&mut self) {
        self.again = false;
        if let Stage::Running { cancel, .. } = &mut self.stage
            && let Some(cancel) = cancel.take()
        {
            cancel.cancel();
        }
    }

    /// Runs once more for the same options, in place of the run under way.
    pub(super) fn again(&mut self) {
        self.stop();
        self.stage = Stage::Running {
            cancel: None,
            quiet: false,
            before: self.take_outcome(),
        };
    }

    /// The run ends without an outcome of its own.
    pub(super) fn halt(&mut self) {
        self.stop();
        if let Some(outcome) = self.take_outcome() {
            self.stage = Stage::Ended(outcome);
        }
    }

    pub(super) fn end(&mut self, outcome: Outcome) {
        self.stage = Stage::Ended(outcome);
    }

    /// Whether the run puts its matches in place of those on show when it ends.
    pub(super) fn quiet(&self) -> bool {
        matches!(self.stage, Stage::Running { quiet: true, .. })
    }

    fn take_outcome(&mut self) -> Option<Outcome> {
        match std::mem::replace(&mut self.stage, Stage::Halted) {
            Stage::Running { before, .. } => before,
            Stage::Halted => None,
            Stage::Ended(outcome) => Some(outcome),
        }
    }
}
