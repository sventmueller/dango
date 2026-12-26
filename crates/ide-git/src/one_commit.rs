//! What the user does with a single commit of the graph (E567, E570): picking it, undoing it, making a tag at it, which
//! stays local as nothing here pushes tags, and seeing what it did to one file.
#![deny(clippy::indexing_slicing)]

use std::ffi::OsString;
use std::path::PathBuf;

use crate::changed::ChangedFile;
use crate::diff::{FileDiff, diff_args, literal_args, parse};
use crate::error::{Error, Result};
use crate::id::CommitId;
use crate::operation::{Operation, Picked};
use crate::remote::word;
use crate::repo::Repository;

/// How making a tag ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tagged {
    /// The tag is there.
    Made,
    /// There is a tag of that name already, which stays as it is.
    Taken,
    /// git takes no such name for a tag.
    InvalidName,
}

/// A commit of a repository, for what is done with it alone.
#[derive(Clone, Copy)]
pub struct OneCommit<'a> {
    repo: &'a Repository,
    commit: &'a CommitId,
}

impl Repository {
    /// The commit `commit` of the repository.
    pub fn one_commit<'a>(&'a self, commit: &'a CommitId) -> OneCommit<'a> {
        OneCommit { repo: self, commit }
    }
}

impl OneCommit<'_> {
    /// Applies what the commit, which is no merge, changed to the current branch as a new commit, with the errors of
    /// [`Repository::merge_branch`]; a stop at conflicts waits for the user.
    pub fn cherry_pick(&self) -> Result<Picked> {
        self.pick(&["cherry-pick"])
    }

    /// Undoes what the commit, which is no merge, changed in a new commit on the current branch, like
    /// [`OneCommit::cherry_pick`].
    pub fn revert(&self) -> Result<Picked> {
        self.pick(&["revert", "--no-edit"])
    }

    /// Runs the cherry-pick or revert `command` of the commit. Where nothing is left to commit git fails and may stay
    /// in the middle of the cherry-pick, which is then forgotten: the working tree is as it was.
    fn pick(&self, command: &[&str]) -> Result<Picked> {
        let repo = self.repo;
        let idle = repo.operation()?.is_none();
        let failure = match repo.integrate(repo.call(command).args([self.commit.as_str()])) {
            Ok(()) => return Ok(Picked::Committed),
            Err(failure) => failure,
        };
        if !idle || !matches!(failure, Error::Failed { code: Some(1), .. }) || repo.has_staged_changes()? {
            return Err(failure);
        }
        if repo.operation()? == Some(Operation::CherryPick) {
            repo.forget_pick(Operation::CherryPick)?;
        }
        Ok(Picked::Nothing)
    }

    /// Makes the tag `name` at the commit: an annotated one with `message`, or without one a tag that is only the name.
    pub fn tag(&self, name: &str, message: Option<&str>) -> Result<Tagged> {
        let repo = self.repo;
        let full = format!("refs/tags/{name}");
        if word(name).is_err() || repo.git().run(repo.call(["check-ref-format", &full]))?.code != 0 {
            return Ok(Tagged::InvalidName);
        }
        let there = repo
            .git()
            .run(repo.call(["rev-parse", "--verify", "--quiet", "--end-of-options", &full]))?;
        if there.code == 0 {
            return Ok(Tagged::Taken);
        }
        let call = match message {
            // A line of the message that starts with `#` stays, which git would drop as a comment; as an argument a
            // message that looks like a path would become one of the server.
            Some(message) => repo
                .call(["tag", "--annotate", "--cleanup=whitespace", "--file=-"])
                .input(message.as_bytes().to_vec()),
            // `tag.gpgSign` would make a signed tag of it, which needs a message.
            None => repo.call(["tag", "--no-sign"]),
        };
        repo.git().ok(call.args([name, self.commit.as_str()]).unlimited())?;
        Ok(Tagged::Made)
    }

    /// The diff of what the commit did to `file`, one of the files [`Repository::file_history`] names, with its former
    /// name for a rename; `None` when it did not touch the file.
    pub fn diff_of(&self, file: &ChangedFile) -> Result<Option<FileDiff>> {
        let repo = self.repo;
        let base = repo.base_of(self.commit)?;
        let mut args = diff_args();
        args.extend([
            OsString::from("-M"),
            base.into(),
            self.commit.as_str().into(),
            OsString::from("--"),
        ]);
        let paths: Vec<PathBuf> = [Some(file.path.clone()), file.from.clone()]
            .into_iter()
            .flatten()
            .collect();
        args.extend(literal_args(&paths));
        let output = repo.git().ok(repo.call(args))?;
        Ok(parse(&output.stdout)?.into_iter().find(|d| d.path() == file.path))
    }
}
