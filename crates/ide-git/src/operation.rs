//! A merge, rebase, cherry-pick or revert that stopped at conflicts and waits for the user, and carrying it on.
//! Abandoning it is [`Destructive::abort_operation`](crate::Destructive::abort_operation).

use crate::error::{Error, Result};
use crate::id::CommitId;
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

/// The most of the sequencer's list that is read, far beyond what a branch's commits take.
const MAX_TODO: u64 = 16 * 1024 * 1024;

/// What the first instruction of the sequencer's list `todo` does.
fn queued_in(todo: &str) -> Option<Operation> {
    match todo.split_whitespace().next()? {
        "pick" | "p" => Some(Operation::CherryPick),
        "revert" => Some(Operation::Revert),
        _ => None,
    }
}

/// The cherry-pick or revert of several commits that still has some to come: a commit the user made themselves where it
/// stopped takes its head away, but not what git's sequencer has left to do.
fn queued(repository: &Repository) -> Result<Option<Operation>> {
    let todo = repository.git_dir().join("sequencer/todo");
    match repository.git().files().read_small(&todo, MAX_TODO) {
        Ok(todo) => Ok(queued_in(&todo)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// The commit the cherry-pick or revert `operation` stopped at; `None` once the user committed it themselves.
fn stopped_at(repository: &Repository, operation: Operation) -> Result<Option<CommitId>> {
    match operation {
        Operation::CherryPick => repository.resolve("CHERRY_PICK_HEAD"),
        Operation::Revert => repository.resolve("REVERT_HEAD"),
        Operation::Merge | Operation::Rebase => Ok(None),
    }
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
        queued(self)
    }

    /// Carries the operation on once every conflict is resolved and staged; a merge commits with the message git
    /// prepared. Hooks run as for a commit. A rebase that stops at the next commit's conflicts gives
    /// `Error::Conflicts` again. A commit to pick or revert that the resolved conflicts left nothing of is passed over.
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
        if stopped_at(self, operation)?.is_some() && !self.has_staged_changes()? {
            let before = self.head()?;
            self.past_empty(self.pass_over(operation))?;
            return Ok(if self.head()? == before {
                Picked::Nothing
            } else {
                Picked::Committed
            });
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
        self.past_empty(Err(crate::run::failure(&output)))?;
        Ok(Picked::Committed)
    }

    /// Goes on from `result`, how picking or reverting several commits went, for as long as it stopped at a commit whose
    /// change is there already, which git takes for a failure.
    pub(crate) fn past_empty(&self, mut result: Result<()>) -> Result<()> {
        let mut last = None;
        while matches!(result, Err(Error::Failed { .. }))
            && let Some((operation, commit)) = self.stopped_at_empty()?
            && last.as_ref() != Some(&commit)
        {
            result = self.pass_over(operation);
            last = Some(commit);
        }
        result
    }

    /// The cherry-pick or revert that stopped with nothing to resolve or commit, and the commit it stopped at.
    fn stopped_at_empty(&self) -> Result<Option<(Operation, CommitId)>> {
        let Some(operation) = self.operation()? else {
            return Ok(None);
        };
        if !self.unmerged_paths()?.is_empty() || self.has_staged_changes()? {
            return Ok(None);
        }
        Ok(stopped_at(self, operation)?.map(|commit| (operation, commit)))
    }

    /// Leaves out the commit the cherry-pick or revert `operation` stopped at and goes on with the next. git keeps the
    /// `sequencer` folder only for several commits.
    fn pass_over(&self, operation: Operation) -> Result<()> {
        if self.git().files().is_dir(&self.git_dir().join("sequencer"))? {
            self.integrate(self.call([operation.command(), "--skip"]))
        } else {
            self.forget_pick(operation)
        }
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
