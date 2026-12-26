//! Taking back parts of a finished turn one by one (E356): a hunk of a changed file, or a file the turn added,
//! deleted, renamed or changed without lines to show as a whole. Each rejection keeps what undoes it. The index is
//! never touched, and nothing is written over what changed since the turn ended.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::{Checkpoint, Checkpoints};
use crate::diff::{Change, FileDiff};
use crate::error::{Error, Result};
use crate::id::CommitId;
use crate::path::{from_bytes, nul_fields};
use crate::staging::{Direction, apply_patch, hunk_patch, mode_patch};

const MODE: &str = "changing a file's mode with its lines";

/// A part of a turn that was taken back, with what brings it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    checkpoint: CommitId,
    kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    /// Hunks of one file, as the patch that was applied backwards and applies forwards to bring them back.
    Hunks {
        path: PathBuf,
        patch: Vec<u8>,
        zero_context: bool,
        /// The file's mode change, when this rejection took it back with the last of its lines.
        mode: Option<Vec<u8>>,
    },
    /// Whole files, put back as they were before the turn.
    Files { paths: Vec<PathBuf> },
}

impl Rejection {
    /// The files it changed, relative to the checkpoints' root.
    pub fn paths(&self) -> Vec<PathBuf> {
        match &self.kind {
            Kind::Hunks { path, .. } => vec![path.clone()],
            Kind::Files { paths } => paths.clone(),
        }
    }
}

/// Whether the hunks of `diff` are taken back one by one; otherwise the file is one part, as a new, deleted, renamed,
/// copied or binary file is, or one whose mode alone changed.
pub fn per_hunk(diff: &FileDiff) -> bool {
    diff.change == Change::Modified && !diff.binary && !diff.hunks.is_empty()
}

/// How many parts of `diff` can be taken back one by one: its hunks, or the file as one.
pub fn parts_of(diff: &FileDiff) -> usize {
    if per_hunk(diff) { diff.hunks.len() } else { 1 }
}

/// The paths a whole-file part of `diff` touches: the old and the new name.
fn file_paths(diff: &FileDiff) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = Vec::new();
    for path in [&diff.old_path, &diff.new_path].into_iter().flatten() {
        if !paths.contains(path) {
            paths.push(path.clone());
        }
    }
    if let Change::Copied { .. } = diff.change {
        // A copy leaves its source alone, so taking it back only removes the copy.
        paths.retain(|p| Some(p) == diff.new_path.as_ref());
    }
    paths
}

impl Checkpoints {
    /// For each file of `diffs`, the turn diff of `checkpoint`, whether each of its parts (see [`parts_of`]) can be
    /// taken back now: a hunk while it still applies backwards, a whole file while it is as the turn left it. Nothing
    /// can while the turn runs.
    pub fn rejectable(&self, checkpoint: &Checkpoint, diffs: &[FileDiff]) -> Result<Vec<Vec<bool>>> {
        let parts = self.space.parts(checkpoint.commit.as_str())?;
        let left_out = self.space.left_out(&parts)?.unwrap_or_default();
        let Some(after) = parts.after else {
            return Ok(diffs.iter().map(|d| vec![false; parts_of(d)]).collect());
        };
        let wholes: Vec<&FileDiff> = diffs.iter().filter(|d| !per_hunk(d)).collect();
        let changed = if wholes.is_empty() {
            BTreeSet::new()
        } else {
            let now = self.space.snapshot(self.max_file_size)?.worktree;
            self.changed_paths(&after, &now)?
        };
        diffs
            .iter()
            .map(|diff| {
                if !per_hunk(diff) {
                    let paths = file_paths(diff);
                    return Ok(vec![paths.iter().all(|p| !changed.contains(p) && !left_out.holds(p))]);
                }
                let all: Vec<usize> = (0..diff.hunks.len()).collect();
                if self.applies_backwards(diff, &all)? {
                    return Ok(vec![true; all.len()]);
                }
                all.iter().map(|&h| self.applies_backwards(diff, &[h])).collect()
            })
            .collect()
    }

    /// Takes back the parts of `diff`, a file of the turn diff of the finished `checkpoint`, at `parts`, after checking
    /// that each still fits; a part that does not is `Error::PatchDoesNotApply` and nothing changes.
    pub fn reject(&self, checkpoint: &Checkpoint, diff: &FileDiff, parts: &[usize]) -> Result<Rejection> {
        let space = self.space.parts(checkpoint.commit.as_str())?;
        let after = space.after.as_ref().ok_or_else(|| Error::Unexpected {
            what: "the turn has not ended".into(),
        })?;
        let kind = if per_hunk(diff) {
            let (patch, zero_context) = hunk_patch(diff, parts, true)?;
            self.apply(patch.clone(), zero_context, Direction::Backwards)?;
            let mode = self.mode_back(diff, &space.worktree);
            Kind::Hunks {
                path: diff.path().to_path_buf(),
                patch,
                zero_context,
                mode,
            }
        } else {
            if parts != [0] {
                return Err(Error::Unexpected {
                    what: format!("{} is one part", diff.path().display()),
                });
            }
            let paths = file_paths(diff);
            // Such a file only looks new, because the turn made it count, and the checkpoint has no copy of it.
            if self
                .space
                .left_out(&space)?
                .is_some_and(|out| paths.iter().any(|p| out.holds(p)))
            {
                return Err(Error::PatchDoesNotApply {
                    output: format!("{} was there before the turn", diff.path().display()),
                });
            }
            self.put_back(&paths, after, &space.worktree)?;
            Kind::Files { paths }
        };
        Ok(Rejection {
            checkpoint: checkpoint.commit.clone(),
            kind,
        })
    }

    /// Brings back what `rejection` took, if the files are still as it left them; otherwise
    /// `Error::PatchDoesNotApply` and nothing changes.
    pub fn undo_rejection(&self, rejection: &Rejection) -> Result<()> {
        match &rejection.kind {
            Kind::Hunks {
                patch,
                zero_context,
                mode,
                ..
            } => {
                self.apply(patch.clone(), *zero_context, Direction::Forwards)?;
                if let Some(mode) = mode {
                    self.apply_mode(mode, Direction::Forwards);
                }
                Ok(())
            }
            Kind::Files { paths } => {
                let parts = self.space.parts(rejection.checkpoint.as_str())?;
                let after = parts.after.ok_or_else(|| Error::Unexpected {
                    what: "the turn has not ended".into(),
                })?;
                self.put_back(paths, &parts.worktree, &after)
            }
        }
    }

    fn applies_backwards(&self, diff: &FileDiff, hunks: &[usize]) -> Result<bool> {
        let (patch, zero_context) = hunk_patch(diff, hunks, true)?;
        let call = self.space.call(["apply", "--check"]);
        match apply_patch(&self.space.git, call, patch, zero_context, Direction::Backwards) {
            Ok(()) => Ok(true),
            Err(Error::PatchDoesNotApply { .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Applies `patch` to the working tree in `direction`, after checking it fits; the copy of a remote workspace
    /// follows.
    fn apply(&self, patch: Vec<u8>, zero_context: bool, direction: Direction) -> Result<()> {
        let check = self.space.call(["apply", "--check"]);
        apply_patch(&self.space.git, check, patch.clone(), zero_context, direction)?;
        apply_patch(
            &self.space.git,
            self.space.call(["apply"]),
            patch,
            zero_context,
            direction,
        )?;
        self.space.disk().follow();
        Ok(())
    }

    /// Takes back the mode change of `diff` once its text is again as in tree `before`, so the last of its hunks
    /// brings the old mode with it; the mode patch that did, if one did.
    fn mode_back(&self, diff: &FileDiff, before: &str) -> Option<Vec<u8>> {
        let mode = mode_patch(diff)?;
        let as_before = self.is_as_in(before, diff.path()).unwrap_or_else(|error| {
            ide_core::diag::report(MODE, error);
            false
        });
        (as_before && self.apply_mode(&mode, Direction::Backwards)).then_some(mode)
    }

    /// Applies the mode patch `mode` in `direction` beside lines that are already in place; `false` where the file has
    /// another mode by now, which stays, or where it failed, which is reported.
    fn apply_mode(&self, mode: &[u8], direction: Direction) -> bool {
        match self.apply(mode.to_vec(), false, direction) {
            Ok(()) => true,
            Err(Error::PatchDoesNotApply { .. }) => false,
            Err(error) => {
                ide_core::diag::report(MODE, error);
                false
            }
        }
    }

    /// Whether the text of `path` is as in `tree`.
    fn is_as_in(&self, tree: &str, path: &Path) -> Result<bool> {
        let Some(was) = self.blob_in(tree, path)? else {
            return Ok(false);
        };
        let call = self.space.call(["hash-object", "--"]).args([path.as_os_str()]);
        Ok(self.space.git.ok(call)?.text() == was)
    }

    fn blob_in(&self, tree: &str, path: &Path) -> Result<Option<String>> {
        let call = self
            .space
            .call(["ls-tree", "-r", "-z", tree, "--"])
            .args([literal(path)]);
        let output = self.space.git.ok(call)?;
        Ok(nul_fields(&output.stdout).next().and_then(|entry| {
            let meta = String::from_utf8_lossy(entry.split(|&b| b == b'\t').next()?);
            meta.split(' ').nth(2).map(String::from)
        }))
    }

    /// Puts `paths` as they are in tree `to`, removing those it lacks, if each is now as in tree `from`; otherwise
    /// `Error::PatchDoesNotApply` and nothing changes. A failure halfway puts back what was there. The copy of a
    /// remote workspace follows.
    fn put_back(&self, paths: &[PathBuf], from: &str, to: &str) -> Result<()> {
        let was = self.present_in(from, paths)?;
        let moved = self.moved_since(paths, from, &was)?;
        if !moved.is_empty() {
            let names: Vec<String> = moved.iter().map(|p| p.display().to_string()).collect();
            return Err(Error::PatchDoesNotApply {
                output: format!("changed since: {}", names.join(", ")),
            });
        }
        let present = self.present_in(to, paths)?;
        let result = self.set_paths(paths, to, &present);
        if result.is_err() {
            // Every path was as in `from`, so writing that again undoes whatever part of the change happened.
            if let Err(error) = self.set_paths(paths, from, &was) {
                ide_core::diag::report("putting files back after a failed undo", error);
            }
        }
        self.space.disk().follow();
        result
    }

    /// Those of `paths` that are not as in tree `from`, which holds `was` of them. A path `from` lacks also counts
    /// when something is there that a snapshot leaves out: an ignored file or one too large.
    fn moved_since(&self, paths: &[PathBuf], from: &str, was: &BTreeSet<PathBuf>) -> Result<Vec<PathBuf>> {
        let now = self.space.snapshot(self.max_file_size)?.worktree;
        let changed = self.changed_paths(from, &now)?;
        let mut moved: Vec<PathBuf> = paths.iter().filter(|p| changed.contains(*p)).cloned().collect();
        let absent: Vec<PathBuf> = paths
            .iter()
            .filter(|p| !was.contains(*p) && !changed.contains(*p))
            .cloned()
            .collect();
        let entries = self.space.disk().entries(&self.space.root, &absent)?;
        moved.extend(
            absent
                .into_iter()
                .zip(entries)
                .filter_map(|(path, entry)| entry.map(|_| path)),
        );
        Ok(moved)
    }

    /// Writes those of `paths` in `present` as they are in `tree` and then removes the rest, so a failed write leaves
    /// nothing missing.
    fn set_paths(&self, paths: &[PathBuf], tree: &str, present: &BTreeSet<PathBuf>) -> Result<()> {
        let (write, remove): (Vec<PathBuf>, Vec<PathBuf>) = paths.iter().cloned().partition(|p| present.contains(p));
        self.space.write_paths(tree, &write)?;
        self.space.remove(&remove)
    }

    fn changed_paths(&self, from: &str, to: &str) -> Result<BTreeSet<PathBuf>> {
        Ok(self
            .space
            .changed(from, to)?
            .into_iter()
            .map(|(_, path)| path)
            .collect())
    }

    fn present_in(&self, tree: &str, paths: &[PathBuf]) -> Result<BTreeSet<PathBuf>> {
        if paths.is_empty() {
            return Ok(BTreeSet::new());
        }
        let call = self
            .space
            .call(["ls-tree", "-r", "-z", "--name-only", tree, "--"])
            .args(paths.iter().map(|p| literal(p)));
        let output = self.space.git.ok(call)?;
        Ok(nul_fields(&output.stdout).map(from_bytes).collect())
    }
}

/// `path` as a pathspec that matches only itself.
fn literal(path: &Path) -> std::ffi::OsString {
    let mut spec = std::ffi::OsString::from(":(literal)");
    spec.push(path.as_os_str());
    spec
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::{Hunk, Line, LineKind};

    fn diff(change: Change, old: Option<&str>, new: Option<&str>, hunks: usize, binary: bool) -> FileDiff {
        let hunk = Hunk {
            old_start: 1,
            old_count: 1,
            new_start: 1,
            new_count: 1,
            section: String::new(),
            lines: vec![Line {
                kind: LineKind::Added,
                old_number: None,
                new_number: Some(1),
                content: b"x".to_vec(),
                missing_newline: false,
            }],
        };
        FileDiff {
            old_path: old.map(PathBuf::from),
            new_path: new.map(PathBuf::from),
            change,
            old_mode: None,
            new_mode: None,
            binary,
            hunks: vec![hunk; hunks],
        }
    }

    #[test]
    fn changed_text_files_split_into_hunks_and_everything_else_is_one_part() {
        assert_eq!(parts_of(&diff(Change::Modified, Some("a"), Some("a"), 3, false)), 3);
        assert_eq!(parts_of(&diff(Change::Modified, Some("a"), Some("a"), 0, false)), 1);
        assert_eq!(parts_of(&diff(Change::Modified, Some("a"), Some("a"), 0, true)), 1);
        assert_eq!(parts_of(&diff(Change::Added, None, Some("a"), 1, false)), 1);
        assert_eq!(parts_of(&diff(Change::Deleted, Some("a"), None, 1, false)), 1);
        let renamed = diff(Change::Renamed { similarity: 90 }, Some("a"), Some("b"), 2, false);
        assert_eq!(parts_of(&renamed), 1);
    }

    #[test]
    fn a_whole_file_part_touches_both_names_but_a_copy_only_its_new_one() {
        let renamed = diff(Change::Renamed { similarity: 90 }, Some("a"), Some("b"), 0, false);
        assert_eq!(file_paths(&renamed), [PathBuf::from("a"), PathBuf::from("b")]);
        let copied = diff(Change::Copied { similarity: 100 }, Some("a"), Some("b"), 0, false);
        assert_eq!(file_paths(&copied), [PathBuf::from("b")]);
        let added = diff(Change::Added, None, Some("n"), 1, false);
        assert_eq!(file_paths(&added), [PathBuf::from("n")]);
    }
}
