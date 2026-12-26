//! A merge, rebase, cherry-pick or revert that stopped at conflicts and waits for the user, and carrying it on.
//! Abandoning it is [`Destructive::abort_operation`](crate::Destructive::abort_operation).

use crate::error::{Error, Result};
use crate::repo::Repository;

/// An operation git stopped in the middle of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// A merge waits for its commit.
    Merge,
    /// A rebase stopped at a commit.
    Rebase,
    /// A cherry-pick stopped at a commit.
    CherryPick,
    /// A revert stopped at a commit.
    Revert,
}

/// How picking or reverting a commit, or carrying an operation on, ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picked {
    /// The current branch has a new commit.
    Committed,
    /// The change is already there, or already undone, so there was nothing to commit.
    Nothing,
}

impl Operation {
    /// The git command that runs it, such as `rebase`.
    fn command(self) -> &'static str {
        match self {
            Operation::Merge => "merge",
            Operation::Rebase => "rebase",
            Operation::CherryPick => "cherry-pick",
            Operation::Revert => "revert",
        }
    }
}

impl Repository {
    /// The operation this working tree is in the middle of; `None` also for `git am`, which the app does not drive.
    pub fn operation(&self) -> Result<Option<Operation>> {
        let dir = self.git_dir();
        let files = self.git().files();
        if files.is_dir(&dir.join("rebase-merge"))? {
            return Ok(Some(Operation::Rebase));
        }
        if files.is_dir(&dir.join("rebase-apply"))? {
            let am = files.exists(&dir.join("rebase-apply/applying"))?;
            return Ok((!am).then_some(Operation::Rebase));
        }
        for (head, operation) in [
            ("MERGE_HEAD", Operation::Merge),
            ("CHERRY_PICK_HEAD", Operation::CherryPick),
            ("REVERT_HEAD", Operation::Revert),
        ] {
            if self.resolve(head)?.is_some() {
                return Ok(Some(operation));
            }
        }
        Ok(None)
    }

    /// Carries the operation on once every conflict is resolved and staged; a merge commits with the message git
    /// prepared. Hooks run as for a commit. A rebase that stops at the next commit's conflicts gives
    /// `Error::Conflicts` again. A cherry-pick or revert of one commit that the resolved conflicts left nothing of is
    /// over without a commit.
    pub fn continue_operation(&self) -> Result<Picked> {
        let Some(operation) = self.operation()? else {
            return Ok(Picked::Committed);
        };
        let unresolved = self.unmerged_paths()?;
        if !unresolved.is_empty() {
            return Err(Error::Conflicts {
                paths: unresolved,
                output: String::new(),
            });
        }
        if self.is_of_one_commit(operation)? && !self.has_staged_changes()? {
            self.forget_pick(operation)?;
            return Ok(Picked::Nothing);
        }
        let args = match operation {
            Operation::Merge => vec!["commit", "--no-edit"],
            other => vec![other.command(), "--continue"],
        };
        let (output, failed_hook) = crate::hooks::run(self.git(), self.call(args).unlimited())?;
        if output.code == 0 {
            return Ok(Picked::Committed);
        }
        if let Some(hook) = failed_hook {
            return Err(Error::HookFailed {
                hook,
                output: output.said(),
            });
        }
        let conflicts = self.unmerged_paths()?;
        if !conflicts.is_empty() {
            return Err(Error::Conflicts {
                paths: conflicts,
                output: output.said(),
            });
        }
        Err(crate::run::failure(&output))
    }

    /// Whether `operation` picks or reverts one commit alone: git keeps the `sequencer` folder only for several.
    fn is_of_one_commit(&self, operation: Operation) -> Result<bool> {
        let picks = matches!(operation, Operation::CherryPick | Operation::Revert);
        Ok(picks && !self.git().files().is_dir(&self.git_dir().join("sequencer"))?)
    }

    /// Ends the cherry-pick or revert `operation` that has nothing left to commit; the working tree stays as it is.
    pub(crate) fn forget_pick(&self, operation: Operation) -> Result<()> {
        self.git().ok(self.call([operation.command(), "--quit"])).map(drop)
    }

    /// Abandons the operation and puts back the state before it began.
    pub(crate) fn abort_operation_with(&self) -> Result<()> {
        let Some(operation) = self.operation()? else {
            return Ok(());
        };
        self.git()
            .ok(self.call([operation.command(), "--abort"]).unlimited())
            .map(drop)
    }
}
