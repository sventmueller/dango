//! What an order's work stands on once its worktree is prepared and its agent configuration frozen: every step after
//! that takes all of it from here, so none runs in no folder or against no commit.

use super::Order;
use crate::checks;
use crate::fault::{Fault, FaultKind, NO_BASE, NO_WORKTREE, NOT_FROZEN};
use crate::ids::{BranchName, CommitHash, FrozenDir, TreeHash, WorktreePath};
use crate::station::FailReason;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ground {
    pub(crate) worktree: WorktreePath,
    pub(crate) frozen: FrozenDir,
    /// The branch it is taken over into.
    pub(crate) target: BranchName,
    /// The target's commit it started from or merged in last.
    pub(crate) base: CommitHash,
    /// The head of its own branch, and that commit's tree.
    pub(crate) head: CommitHash,
    pub(crate) tree: TreeHash,
}

/// What an order's work has nothing to stand on for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Missing {
    Worktree,
    Configuration,
    /// A branch with a commit to start from.
    Base,
}

impl Missing {
    pub(crate) fn fault(self) -> Fault {
        let (code, detail) = match self {
            Missing::Worktree => (NO_WORKTREE, "the order's worktree is gone"),
            Missing::Configuration => (NOT_FROZEN, "the order's agent configuration is not frozen"),
            Missing::Base => (NO_BASE, "the order has no branch with a commit to start from"),
        };
        Fault::new(FaultKind::NeedsUser, code, detail)
    }

    /// Why the order stops.
    pub(crate) fn reason(self) -> FailReason {
        let effect = match self {
            Missing::Worktree | Missing::Base => "prepare worktree",
            Missing::Configuration => checks::FREEZE,
        };
        FailReason::Effect {
            effect: effect.into(),
            fault: self.fault(),
        }
    }
}

impl Order {
    /// The folder its agent configuration is frozen in, which also what it publishes is scanned with.
    pub(crate) fn configuration(&self) -> Result<FrozenDir, Missing> {
        self.work().frozen().cloned().ok_or(Missing::Configuration)
    }

    /// The branch and commit its worktree starts from.
    pub(crate) fn starting_point(&self) -> Result<(BranchName, CommitHash), Missing> {
        let base = self.base();
        base.branch.clone().zip(base.commit.clone()).ok_or(Missing::Base)
    }

    pub(crate) fn ground(&self) -> Result<Ground, Missing> {
        let work = self.work();
        let worktree = work.worktree().ok_or(Missing::Worktree)?;
        let (target, base) = self.starting_point()?;
        let (head, tree) = work.head().ok_or(Missing::Worktree)?;
        Ok(Ground {
            worktree: worktree.clone(),
            frozen: self.configuration()?,
            target,
            base,
            head: head.clone(),
            tree: tree.clone(),
        })
    }
}
