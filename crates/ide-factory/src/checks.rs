//! The names under which a check that could not run stops its order, as [`FailReason::Effect`] keeps them in the log:
//! such a check neither passed nor failed, so the order stops with the reason and goes on when the user tries again.
//!
//! [`FailReason::Effect`]: crate::station::FailReason::Effect

use std::error::Error;
use std::sync::Arc;

use ide_core::explain::{Explain, Explained};

use crate::fault::Fault;

/// Listing and classifying the changed files.
pub const CHANGED_FILES: &str = "changed files";
/// Judging the changed files by the order's path scope.
pub const PATH_SCOPE: &str = "path scope";
/// The secrets scan of a turn's changes or of the review.
pub const SECRETS_SCAN: &str = "secrets scan";
/// Watching the repository's refs during a turn.
pub const REF_WATCH: &str = "ref watch";
/// Running a gate command.
pub const GATE: &str = "gate";
/// Collecting what the reviewer reads.
pub const REVIEW_INPUT: &str = "review input";
/// Reading the inputs outside the tree.
pub const MANIFEST: &str = "manifest";
/// Freezing the agent configuration.
pub const FREEZE: &str = "freeze configuration";
/// Knowing what the day spent already, before a turn.
pub const DAY_BUDGET: &str = "day budget";

/// An error that keeps a step of an order from its result.
pub trait Faulty: Error + Send + Sync {
    /// What the order's log keeps of it.
    fn fault(&self) -> Fault;
}

impl Faulty for Explained {
    fn fault(&self) -> Fault {
        Fault::said(self.explain())
    }
}

/// Why a check has no result: the app's own error, which the core only hands on and puts into the log as its fault.
#[derive(Clone)]
pub struct Cause(Arc<dyn Reason>);

/// What a [`Cause`] can hold.
trait Reason: Faulty {
    fn as_error(&self) -> &(dyn Error + 'static);
}

impl<E: Faulty + 'static> Reason for E {
    fn as_error(&self) -> &(dyn Error + 'static) {
        self
    }
}

impl Cause {
    pub fn fault(&self) -> Fault {
        self.0.fault()
    }

    /// The error itself.
    pub fn source(&self) -> &(dyn Error + 'static) {
        self.0.as_error()
    }
}

impl<E: Faulty + 'static> From<E> for Cause {
    fn from(error: E) -> Cause {
        Cause(Arc::new(error))
    }
}

/// Two causes are the same when the log keeps the same of them.
impl PartialEq for Cause {
    fn eq(&self, other: &Cause) -> bool {
        self.fault() == other.fault()
    }
}

impl std::fmt::Debug for Cause {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
