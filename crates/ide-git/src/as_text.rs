//! The diff a secrets check reads (C52), in which nothing the builder writes keeps a line out of the check.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ide_process::private_dir::PrivateDir;

use crate::diff::{FileDiff, diff_args, parse};
use crate::error::{Error, Result};
use crate::path::{bytes, from_bytes, nul_fields};
use crate::remote::word;
use crate::repo::Repository;
use crate::run::{Call, failure};
use crate::untrusted::Policy;

const SUBMODULE: &str = "160000";
const NO_FILE: &str = "000000";

impl Repository {
    /// The diffs of every file between `revision` and the working tree, untracked ones as new: binary files and those
    /// marked `-diff` as text too, without textconv or an external diff, and without the attributes of the working
    /// tree, the user's attributes file or the system's.
    pub fn diff_since_as_text(&self, revision: &str) -> Result<Vec<FileDiff>> {
        match diff_from_an_empty_attribute_tree(self, revision) {
            // git before 2.41 does not know the option.
            Err(Error::Failed {
                code: Some(129),
                output,
                ..
            }) if output.contains("--attr-source") && !self.git().is_there() => diff_outside(self, revision),
            done => done,
        }
    }
}

fn diff_from_an_empty_attribute_tree(repo: &Repository, revision: &str) -> Result<Vec<FileDiff>> {
    let source = OsString::from(format!("--attr-source={}", repo.empty_tree()?));
    let as_text = |tail: &[OsString]| {
        let args = std::iter::once(source.clone()).chain(text_args(tail));
        repo.call(args).env("GIT_ATTR_NOSYSTEM", "1")
    };
    let output = repo
        .git()
        .ok(as_text(&["-M".into(), word(revision)?.into(), "--".into()]))?;
    let mut diffs = parse(&output.stdout)?;
    for path in repo.untracked(&[])? {
        let call = as_text(&no_index(Path::new("/dev/null"), &path));
        diffs.extend(compared(repo, call, None, Some(&path))?);
    }
    Ok(diffs)
}

/// The same for an older git: each file's two versions compared in a folder outside the repository, where no
/// attributes apply.
fn diff_outside(repo: &Repository, revision: &str) -> Result<Vec<FileDiff>> {
    let dir = PrivateDir::new("ide-git-text")?;
    let mut diffs = Vec::new();
    for change in changed_since(repo, revision)? {
        diffs.extend(compared_outside(repo, dir.path(), &change)?);
    }
    for path in repo.untracked(&[])? {
        let new = Change {
            old: None,
            new: Some(path),
        };
        diffs.extend(compared_outside(repo, dir.path(), &new)?);
    }
    Ok(diffs)
}

/// What differs from `revision`, submodules left out.
fn changed_since(repo: &Repository, revision: &str) -> Result<Vec<Change>> {
    let args = ["diff-index", "--raw", "--no-abbrev", "-z", "-M", word(revision)?, "--"];
    let output = repo.git().ok(repo.call(args))?;
    changes(&output.stdout).ok_or_else(|| Error::Unexpected {
        what: "diff-index output".into(),
    })
}

fn compared_outside(repo: &Repository, dir: &Path, change: &Change) -> Result<Vec<FileDiff>> {
    let nothing = || PathBuf::from("/dev/null");
    let old = match &change.old {
        Some((_, blob)) => {
            let content = crate::conflict::blobs(repo, std::iter::once(blob.as_str()))?;
            let old = dir.join("old");
            std::fs::write(&old, content.concat())?;
            old
        }
        None => nothing(),
    };
    let new = match &change.new {
        Some(path) => {
            let path = repo.root().join(path);
            match std::fs::read_link(&path) {
                Ok(target) => {
                    let new = dir.join("new");
                    std::fs::write(&new, bytes(&target))?;
                    new
                }
                Err(_) => path,
            }
        }
        None => nothing(),
    };
    let args = text_args(&no_index(&old, &new));
    let call = Call::new(dir, args, Policy::Untrusted).env("GIT_ATTR_NOSYSTEM", "1");
    let old_path = change.old.as_ref().map(|(path, _)| path.as_path());
    compared(repo, call, old_path, change.new.as_deref())
}

/// The diff `call` prints of two files, which get their paths in the repository.
fn compared(repo: &Repository, call: Call<'_>, old: Option<&Path>, new: Option<&Path>) -> Result<Vec<FileDiff>> {
    let output = repo.git().run(call)?;
    if output.code > 1 {
        return Err(failure(&output));
    }
    let mut diffs = parse(&output.stdout)?;
    for diff in &mut diffs {
        diff.old_path = old.map(Path::to_path_buf);
        diff.new_path = new.map(Path::to_path_buf);
    }
    Ok(diffs)
}

/// A file that differs: its path and blob before, and its path in the working tree.
#[derive(Debug, PartialEq, Eq)]
struct Change {
    old: Option<(PathBuf, String)>,
    new: Option<PathBuf>,
}

/// The changes in what `git diff-index --raw -z` printed: `:<mode> <mode> <blob> <blob> <status>`, then the path, or
/// for a rename both.
fn changes(printed: &[u8]) -> Option<Vec<Change>> {
    let mut fields = nul_fields(printed);
    let mut changes = Vec::new();
    while let Some(head) = fields.next() {
        let head = std::str::from_utf8(head).ok()?.strip_prefix(':')?;
        let [old_mode, new_mode, blob, _, status] = head.split(' ').collect::<Vec<_>>().try_into().ok()?;
        let path = from_bytes(fields.next()?);
        let new = match status.as_bytes().first()? {
            b'D' => None,
            b'R' | b'C' => Some(from_bytes(fields.next()?)),
            _ => Some(path.clone()),
        };
        let old = (old_mode != NO_FILE && old_mode != SUBMODULE).then(|| (path, blob.to_owned()));
        let new = new.filter(|_| new_mode != SUBMODULE);
        if old.is_some() || new.is_some() {
            changes.push(Change { old, new });
        }
    }
    Some(changes)
}

fn text_args(tail: &[OsString]) -> Vec<OsString> {
    let mut args = vec!["-c".into(), "core.attributesFile=/dev/null".into()];
    args.extend(diff_args());
    args.push("--text".into());
    args.extend_from_slice(tail);
    args
}

fn no_index(old: &Path, new: &Path) -> [OsString; 4] {
    ["--no-index".into(), "--".into(), old.into(), new.into()]
}
