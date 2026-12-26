//! A status of only the files that changed since the last full one, merged into it (E363): a few changed files in a
//! large tree cost a few `lstat`s instead of a walk of the whole tree.
#![deny(clippy::indexing_slicing)]

use std::collections::HashSet;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use super::{EntryKind, Status, StatusEntry, StatusOptions, Untracked, parse};
use crate::error::Result;
use crate::repo::Repository;

/// The fewest file paths that are read with a full status instead.
pub const MOST_SCOPED_PATHS: usize = 500;

/// The status after only `paths` changed since `base`, the last full status read with the same `options`: git
/// reads just those paths, each taken literally, and their entries replace theirs in `base`, both sides of a
/// rename included; the branch and the stash stay as `base` has them. `None` where only a full status can tell:
/// [`MOST_SCOPED_PATHS`] paths or more, a path outside the working tree, untracked folders shown as one entry,
/// ignored files, or an entry for a path that was not asked about, such as a rename to a file that did not change.
pub fn status_of_paths(
    repo: &Repository,
    base: &Status,
    options: StatusOptions,
    paths: &[PathBuf],
) -> Result<Option<Status>> {
    if paths.len() >= MOST_SCOPED_PATHS || options.ignored || options.untracked == Untracked::Folders {
        return Ok(None);
    }
    let mut asked: HashSet<PathBuf> = HashSet::new();
    for path in paths {
        match crate::path::relative(repo.root(), path) {
            Ok(relative) if !relative.as_os_str().is_empty() => asked.insert(relative),
            _ => return Ok(None),
        };
    }
    for entry in &base.entries {
        if let Some(from) = renamed_from(entry)
            && (asked.contains(&entry.path) || asked.contains(from))
        {
            asked.insert(entry.path.clone());
            asked.insert(from.to_path_buf());
        }
    }
    if asked.is_empty() {
        return Ok(Some(base.clone()));
    }
    let Some(scoped) = status_at(repo, options, &asked)? else {
        return Ok(None);
    };
    let mut entries: Vec<StatusEntry> = base
        .entries
        .iter()
        .filter(|entry| !touched(entry, &asked))
        .cloned()
        .collect();
    entries.extend(scoped);
    entries.sort_by(|a, b| order(a).cmp(&order(b)));
    Ok(Some(Status {
        branch: base.branch.clone(),
        stash: base.stash,
        entries,
    }))
}

/// The entries of `paths` alone; `None` when git names any other path, or refuses one, as a path inside a
/// submodule makes it.
fn status_at(repo: &Repository, options: StatusOptions, paths: &HashSet<PathBuf>) -> Result<Option<Vec<StatusEntry>>> {
    let untracked = match options.untracked {
        Untracked::No => "--untracked-files=no",
        Untracked::Folders => "--untracked-files=normal",
        Untracked::All => "--untracked-files=all",
    };
    let mut specs: Vec<std::ffi::OsString> = paths
        .iter()
        .map(|path| {
            let mut spec = std::ffi::OsString::from(":(literal)");
            spec.push(path.as_os_str());
            spec
        })
        .collect();
    specs.sort();
    let call = repo
        .call(["--no-optional-locks", "status", "--porcelain=v2", "-z", untracked, "--"])
        .args(specs);
    let output = repo.git().run(call)?;
    if output.code != 0 {
        return Ok(None);
    }
    let entries = parse(&output.stdout)?.entries;
    let named_elsewhere = entries
        .iter()
        .any(|entry| !paths.contains(&entry.path) || renamed_from(entry).is_some_and(|from| !paths.contains(from)));
    Ok((!named_elsewhere).then_some(entries))
}

/// The old path of a renamed or copied entry.
fn renamed_from(entry: &StatusEntry) -> Option<&Path> {
    match &entry.kind {
        EntryKind::Renamed { from, .. } | EntryKind::Copied { from, .. } => Some(from),
        _ => None,
    }
}

/// Whether `entry` is about one of `paths` or a file below one, by either of its sides.
fn touched(entry: &StatusEntry, paths: &HashSet<PathBuf>) -> bool {
    let named = |path: &Path| path.ancestors().any(|above| paths.contains(above));
    named(&entry.path) || renamed_from(entry).is_some_and(named)
}

/// Where git lists `entry`: changed and unmerged files, then untracked, then ignored ones, each by the bytes of their
/// path.
pub(crate) fn order(entry: &StatusEntry) -> (u8, &[u8]) {
    let group = match entry.kind {
        EntryKind::Untracked => 1,
        EntryKind::Ignored => 2,
        _ => 0,
    };
    (group, entry.path.as_os_str().as_bytes())
}
