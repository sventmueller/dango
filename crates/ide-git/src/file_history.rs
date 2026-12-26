//! The history of one file: the commits that changed it, across renames (E567).
#![deny(clippy::indexing_slicing)]

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::branch::{Commit, parse_commit};
use crate::changed::{ChangedFile, name_status};
use crate::diff::{Change, literal_args};
use crate::error::Result;
use crate::id::CommitId;
use crate::path::{from_bytes, relative};
use crate::repo::Repository;
use crate::status::{EntryKind, StatusOptions, Untracked};

/// Starts each commit in git's output, so that it cannot be taken for one of its file's fields.
const RECORD: u8 = 0x1e;

/// A commit of a file's history and what it did to the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCommit {
    pub commit: Commit,
    /// The file as the commit left it, with the path it had then.
    pub file: ChangedFile,
    /// Whether the current branch contains the commit.
    pub in_head: bool,
}

/// The commits that changed a file, newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileHistory {
    /// The file, relative to the repository's root.
    pub path: PathBuf,
    pub commits: Vec<FileCommit>,
    /// Whether older ones follow.
    pub more: bool,
}

impl FileHistory {
    /// The history in `output`, which git was asked for up to one commit past `limit`; `outside` are the commits the
    /// current branch lacks.
    fn read(output: &[u8], limit: usize, outside: &HashSet<CommitId>) -> FileHistory {
        let mut commits = parse_log(output);
        let more = commits.len() > limit;
        commits.truncate(limit);
        FileHistory {
            path: PathBuf::new(),
            commits: commits
                .into_iter()
                .map(|(commit, file)| FileCommit {
                    in_head: !outside.contains(&commit.hash),
                    commit,
                    file,
                })
                .collect(),
            more,
        }
    }
}

impl Repository {
    /// The rename or copy that gave `path`, a file of the repository, a name HEAD does not know yet; its history goes on
    /// under the former one, as git follows a rename only once it is committed.
    pub fn uncommitted_rename(&self, path: &Path) -> Result<Option<ChangedFile>> {
        let path = relative(self.root(), path)?;
        let mut in_head = OsString::from("HEAD:");
        in_head.push(&path);
        let known = ["rev-parse", "--verify", "--quiet", "--end-of-options"].map(OsStr::new);
        if self.git().run(self.call(known).args([&in_head]))?.code == 0 {
            return Ok(None);
        }
        let status = self.status(StatusOptions {
            untracked: Untracked::No,
            ignored: false,
        })?;
        let Some(entry) = status.entries.into_iter().find(|entry| entry.path == path) else {
            return Ok(None);
        };
        let (change, from) = match entry.kind {
            EntryKind::Renamed { from, score } => (Change::Renamed { similarity: score }, from),
            EntryKind::Copied { from, score } => (Change::Copied { similarity: score }, from),
            _ => return Ok(None),
        };
        Ok(Some(ChangedFile {
            path,
            change,
            from: Some(from),
        }))
    }

    /// The last `limit` commits of the current branch that changed `path`, a file of the repository, and the names it
    /// had before. A merge counts when its file differs from the one of every parent. With `seen_in`, a commit the
    /// current branch lacks, the history starts there instead.
    pub fn file_history(&self, path: &Path, limit: usize, seen_in: Option<&CommitId>) -> Result<FileHistory> {
        let path = relative(self.root(), path)?;
        let outside = match seen_in {
            Some(commit) => outside_head(self, commit)?,
            None => HashSet::new(),
        };
        let start = match seen_in {
            Some(commit) if outside.contains(commit) => commit.as_str(),
            _ if self.head()?.is_none() => {
                return Ok(FileHistory {
                    path,
                    ..FileHistory::default()
                });
            }
            _ => "HEAD",
        };
        // git counts `--skip` in commits looked at, not listed, while it follows renames, so every page starts at the
        // top.
        let count = format!("--max-count={}", limit.saturating_add(1));
        let mut args: Vec<OsString> = [
            "-c",
            "log.showSignature=false",
            "log",
            "--follow",
            "-c",
            "-M",
            "--name-status",
            "-z",
            "--no-color",
            "--no-ext-diff",
            "--decorate=short",
            &count,
            "--format=%x1e%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%D%x1f%s%x1f%b",
            start,
            "--",
        ]
        .map(OsString::from)
        .to_vec();
        args.extend(literal_args(std::slice::from_ref(&path)));
        let output = self.git().ok(self.call(args))?;
        Ok(FileHistory {
            path,
            ..FileHistory::read(&output.stdout, limit, &outside)
        })
    }
}

/// The commits `commit` reaches and HEAD of `repo` does not; all of them before the first commit of the current branch.
fn outside_head(repo: &Repository, commit: &CommitId) -> Result<HashSet<CommitId>> {
    let mut args = vec!["rev-list", commit.as_str()];
    if repo.head()?.is_some() {
        args.extend(["--not", "HEAD"]);
    }
    args.push("--");
    let output = repo.git().ok(repo.call(args))?;
    Ok(output.text().lines().map(CommitId::from_git).collect())
}

/// The commits of `git log --name-status -z` whose format starts with [`RECORD`], each with the one file it lists.
fn parse_log(output: &[u8]) -> Vec<(Commit, ChangedFile)> {
    let mut commits = Vec::new();
    let mut open = None;
    let mut fields = output.split(|&b| b == 0);
    while let Some(field) = fields.next() {
        let field = field.strip_prefix(b"\n").unwrap_or(field);
        if let Some(record) = field.strip_prefix(&[RECORD]) {
            open = parse_commit(record);
        } else if !field.is_empty() {
            let file = changed_file(field, &mut fields);
            commits.extend(open.take().zip(file));
        }
    }
    commits
}

/// The file `status` is of, whose paths come next in `fields` and may begin with any byte; a merge has a status letter
/// for each parent and one path.
fn changed_file<'a>(status: &'a [u8], fields: &mut impl Iterator<Item = &'a [u8]>) -> Option<ChangedFile> {
    let of_merge = status.len() > 1 && status.iter().all(u8::is_ascii_uppercase);
    if !of_merge {
        let paths = if matches!(status.first(), Some(b'R' | b'C')) {
            2
        } else {
            1
        };
        let entry: Vec<&[u8]> = std::iter::once(status).chain(fields.take(paths)).collect();
        return name_status(&entry.join(&0)).into_iter().next();
    }
    let all = |letter: u8| status.iter().all(|&b| b == letter);
    let change = if all(b'A') {
        Change::Added
    } else if all(b'D') {
        Change::Deleted
    } else {
        Change::Modified
    };
    Some(ChangedFile {
        path: from_bytes(fields.next()?),
        change,
        from: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(hash: &str, parents: &str, files: &str) -> String {
        format!(
            "\u{1e}{hash}\u{1f}{parents}\u{1f}Ann\u{1f}ann@example.org\u{1f}7\u{1f}\u{1f}{hash} done\u{1f}body\n\0{files}"
        )
    }

    fn read(output: &str, limit: usize) -> FileHistory {
        FileHistory::read(output.as_bytes(), limit, &HashSet::new())
    }

    fn listed(history: &FileHistory) -> Vec<(&str, String, Change, Option<String>)> {
        let name = |path: &Path| path.display().to_string();
        history
            .commits
            .iter()
            .map(|c| {
                let from = c.file.from.as_deref().map(name);
                (c.commit.hash.as_str(), name(&c.file.path), c.file.change, from)
            })
            .collect()
    }

    #[test]
    fn a_rename_names_both_paths_and_older_commits_carry_the_old_one() {
        let output = [
            record("c", "b", "\nM\0new.rs\0"),
            record("b", "a", "\nR094\0old.rs\0new.rs\0"),
            record("a", "", "\nA\0old.rs\0"),
        ]
        .concat();
        assert_eq!(
            listed(&read(&output, 10)),
            [
                ("c", "new.rs".into(), Change::Modified, None),
                (
                    "b",
                    "new.rs".into(),
                    Change::Renamed { similarity: 94 },
                    Some("old.rs".into())
                ),
                ("a", "old.rs".into(), Change::Added, None),
            ]
        );
    }

    #[test]
    fn a_merge_carries_a_status_for_each_parent_and_one_path() {
        let output = [
            record("m", "a b", "\0MM\0src/a b.rs\0"),
            record("n", "a b", "\0AA\0src/a b.rs\0"),
            record("o", "a b", "\0DD\0src/a b.rs\0"),
            record("p", "a b", "\0MR\0src/a b.rs\0"),
        ]
        .concat();
        let history = read(&output, 10);
        let changes: Vec<Change> = history.commits.iter().map(|c| c.file.change).collect();
        assert_eq!(
            changes,
            [Change::Modified, Change::Added, Change::Deleted, Change::Modified]
        );
        assert!(history.commits.iter().all(|c| c.file.path == Path::new("src/a b.rs")));
        assert_eq!(history.commits[0].commit.parents.len(), 2);
    }

    #[test]
    fn a_name_may_begin_with_what_separates_commits() {
        let output = [
            record("c", "a b", "\0MM\0\u{1e}new.rs\0"),
            record("b", "a", "\nR100\0\nold.rs\0\u{1e}new.rs\0"),
            record("a", "", "\nA\0\nold.rs\0"),
        ]
        .concat();
        let history = read(&output, 10);
        let paths: Vec<_> = history.commits.iter().map(|c| c.file.path.to_str().unwrap()).collect();
        assert_eq!(paths, ["\u{1e}new.rs", "\u{1e}new.rs", "\nold.rs"]);
        assert_eq!(history.commits[1].file.from.as_deref(), Some(Path::new("\nold.rs")));
    }

    #[test]
    fn a_file_deleted_and_added_again_keeps_every_commit() {
        let output = [
            record("d", "c", "\nA\0a.rs\0"),
            record("c", "b", "\nD\0a.rs\0"),
            record("b", "a", "\nA\0a.rs\0"),
        ]
        .concat();
        let changes: Vec<Change> = read(&output, 10).commits.iter().map(|c| c.file.change).collect();
        assert_eq!(changes, [Change::Added, Change::Deleted, Change::Added]);
    }

    #[test]
    fn a_page_ends_at_its_limit_and_says_whether_older_commits_follow() {
        let output: String = ["c", "b", "a"].map(|hash| record(hash, "x", "\nM\0a.rs\0")).concat();
        let page = read(&output, 2);
        assert_eq!((page.commits.len(), page.more), (2, true));
        let all = read(&output, 3);
        assert_eq!((all.commits.len(), all.more), (3, false));
        assert_eq!(read("", 3), FileHistory::default());
    }

    #[test]
    fn a_commit_without_its_file_is_left_out_and_one_outside_the_branch_is_told() {
        let output = [record("b", "a", ""), record("a", "", "\nA\0a.rs\0")].concat();
        let outside = [CommitId::from_git("a")].into();
        let history = FileHistory::read(output.as_bytes(), 5, &outside);
        assert_eq!(history.commits.len(), 1);
        assert!(!history.commits[0].in_head);
        assert_eq!(history.commits[0].commit.body, "body");
    }
}
