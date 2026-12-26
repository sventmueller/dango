//! Bringing a checkpoint back without overwriting what the user changed since, and with a way back.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::disk::Entry;
use super::{Checkpoint, CheckpointKind, Checkpoints, Parts};
use crate::error::Result;
use crate::path::all_relative;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreOptions {
    /// Overwrite files the user changed since, too.
    pub force: bool,
    /// Files to leave as they are, such as those the user chose to keep after a report.
    pub keep: Vec<PathBuf>,
    /// Bring back the index as well, when HEAD has not moved since.
    pub index: bool,
}

impl Default for RestoreOptions {
    fn default() -> RestoreOptions {
        RestoreOptions {
            force: false,
            keep: Vec::new(),
            index: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Restore {
    /// Nothing was changed, because the user changed these files after the checkpoint; restore with `force`, or with
    /// them in `keep`.
    UserChanges(Vec<PathBuf>),
    /// The checkpoint is back.
    Restored(Box<Restored>),
}

/// What a restore did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    /// Files written with their content at the checkpoint.
    pub written: Vec<PathBuf>,
    /// Files deleted because they did not exist at the checkpoint.
    pub removed: Vec<PathBuf>,
    /// Files left as they are: on the caller's request, or because they were there at the checkpoint without being
    /// in it, or because writing them would delete something no checkpoint can hold.
    pub kept: Vec<PathBuf>,
    /// The unsaved buffers at the checkpoint, for the editor to take back.
    pub buffers: Vec<(PathBuf, Vec<u8>)>,
    /// Whether the index was brought back.
    pub index_restored: bool,
    /// Whether HEAD points elsewhere than at the checkpoint, such as after an agent's commit; branches and HEAD are
    /// never moved by a restore.
    pub head_moved: bool,
    /// The checkpoint of the state before the restore, which undoes it.
    pub undo: Checkpoint,
}

impl Checkpoints {
    /// Brings the working tree back to `checkpoint`. Files the user changed after it — between the end of a turn and
    /// the start of the next, or since the last end — are reported and nothing changes, unless `options` force it or
    /// keep them. Files created since are deleted, except those that were there but left out of the checkpoint, such as
    /// ignored ones. What a snapshot leaves out by now but the restore would overwrite is reported too. The state before is
    /// taken as a checkpoint first, so a restore can itself be restored away.
    pub fn restore(&self, checkpoint: &Checkpoint, options: &RestoreOptions) -> Result<Restore> {
        let target = self.space.parts(checkpoint.commit.as_str())?;
        let mut now = self.space.snapshot(self.max_file_size)?;
        let mut changed = self.space.changed(&target.worktree, &now.worktree)?;
        let unseen = self.unseen(&changed, &now.worktree)?;
        if !unseen.files.is_empty() {
            now.worktree = self.space.with_files(&now.worktree, &unseen.files)?;
            changed = self.space.changed(&target.worktree, &now.worktree)?;
        }
        let left_out = self.space.left_out(&target)?;
        let was_there = |status: u8, path: &Path| status == b'A' && left_out.as_ref().is_some_and(|l| l.holds(path));
        let keep: BTreeSet<PathBuf> = all_relative(&self.space.root, &options.keep)?.into_iter().collect();
        if !options.force {
            let mut user = self.user_changes(checkpoint, &now.worktree)?;
            user.extend(unseen.files);
            user.extend(unseen.folders.iter().cloned());
            if left_out.is_none() {
                user.extend(perhaps_ignored_before(&changed));
            }
            let conflicts: Vec<PathBuf> = changed
                .iter()
                .filter(|(status, path)| user.contains(path) && !keep.contains(path) && !was_there(*status, path))
                .map(|(_, path)| path.clone())
                .collect();
            if !conflicts.is_empty() {
                return Ok(Restore::UserChanges(conflicts));
            }
        }
        let left_out_now = self.space.note_left_out(&now.skipped)?;
        let before = Parts {
            worktree: now.worktree,
            index: now.index,
            buffers: None,
            after: None,
            left_out: Some(left_out_now),
        };
        let undo = self.record(
            &checkpoint.thread,
            &checkpoint.label,
            CheckpointKind::BeforeRestore,
            &before,
        )?;
        let mut stays = unseen.folders;
        stays.extend(
            changed
                .iter()
                .filter(|(status, path)| was_there(*status, path) || (*status != b'D' && keep.contains(path)))
                .map(|(_, path)| path.clone()),
        );
        let above: BTreeSet<&Path> = stays.iter().flat_map(|path| path.ancestors()).collect();
        let (mut written, mut removed, mut kept) = (Vec::new(), Vec::new(), Vec::new());
        for (status, path) in changed {
            // Writing a file replaces a folder at its path and a file at one of its folders' paths.
            let blocked =
                status != b'A' && (above.contains(path.as_path()) || path.ancestors().any(|dir| stays.contains(dir)));
            if keep.contains(&path) || stays.contains(&path) || blocked {
                kept.push(path);
            } else if status == b'A' {
                removed.push(path);
            } else {
                written.push(path);
            }
        }
        self.space.remove(&removed)?;
        self.space.write_paths(&target.worktree, &written)?;
        self.space.disk().follow();
        let head_moved = self.space.repository && self.space.head()? != checkpoint.base;
        let index_restored = match (&target.index, options.index && self.space.repository && !head_moved) {
            (Some(index), true) => {
                self.space.restore_index(index)?;
                true
            }
            _ => false,
        };
        let buffers = match &target.buffers {
            Some(tree) => self.space.read_blobs(tree)?,
            None => Vec::new(),
        };
        let undo = self.finish(&undo)?;
        Ok(Restore::Restored(Box::new(Restored {
            written,
            removed,
            kept,
            buffers,
            index_restored,
            head_moved,
            undo,
        })))
    }

    /// What stands where the restore would write but is not in the snapshot `now`: `changed` calls such a file deleted,
    /// though it is only ignored or too large by now.
    fn unseen(&self, changed: &[(u8, PathBuf)], now: &str) -> Result<Unseen> {
        let of = |wanted: u8| {
            changed
                .iter()
                .filter(move |(status, _)| *status == wanted)
                .map(|(_, path)| path)
        };
        let gone: BTreeSet<&Path> = of(b'D').map(PathBuf::as_path).collect();
        let places: BTreeSet<&Path> = gone
            .iter()
            .flat_map(|path| path.ancestors())
            .filter(|path| !path.as_os_str().is_empty())
            .collect();
        let places: Vec<PathBuf> = places.into_iter().map(Path::to_path_buf).collect();
        let entries = self.space.disk().entries(&self.space.root, &places)?;
        let seen: BTreeSet<&PathBuf> = of(b'A').collect();
        let folded: BTreeSet<String> = seen.iter().map(|path| fold(path)).collect();
        let mut links: BTreeSet<&Path> = BTreeSet::new();
        let (mut files, mut renamed, mut folders) = (Vec::new(), Vec::new(), Vec::new());
        for (place, entry) in places.iter().zip(entries) {
            if place.ancestors().skip(1).any(|above| links.contains(above)) {
                continue;
            }
            match entry {
                Some(Entry::Other) if gone.contains(place.as_path()) => folders.push(place.clone()),
                Some(Entry::Other) | None => {}
                Some(found) => {
                    if found == Entry::Link {
                        links.insert(place);
                    }
                    if seen.contains(place) {
                        continue;
                    }
                    // Where case does not count, a file renamed only in case is still found under its old name.
                    if folded.contains(&fold(place)) {
                        renamed.push(place.clone());
                    } else {
                        files.push(place.clone());
                    }
                }
            }
        }
        let asked: Vec<PathBuf> = renamed.iter().chain(&folders).cloned().collect();
        let untaken = self.space.not_in(now, &asked)?;
        files.extend(renamed.into_iter().filter(|path| untaken.contains(path)));
        folders.retain(|folder| untaken.iter().any(|path| path.starts_with(folder)));
        Ok(Unseen {
            files,
            folders: folders.into_iter().collect(),
        })
    }

    /// The files changed outside the turns since `checkpoint`. A turn that never ended but has a later one is not
    /// running, so what changed until that one may be the user's.
    fn user_changes(&self, checkpoint: &Checkpoint, now: &str) -> Result<BTreeSet<PathBuf>> {
        let later: Vec<Checkpoint> = self
            .list(Some(&checkpoint.thread))?
            .into_iter()
            .filter(|c| c.number >= checkpoint.number)
            .collect();
        let mut user = BTreeSet::new();
        for (i, current) in later.iter().enumerate() {
            let parts = self.space.parts(current.commit.as_str())?;
            let from = if current.finished {
                parts.after
            } else {
                later
                    .get(i + 1)
                    .is_some_and(|next| next.kind == CheckpointKind::Turn)
                    .then_some(parts.worktree)
            };
            let Some(from) = from else {
                continue;
            };
            let next = match later.get(i + 1) {
                Some(next) => self.space.parts(next.commit.as_str())?.worktree,
                None => now.to_string(),
            };
            user.extend(self.space.changed(&from, &next)?.into_iter().map(|(_, path)| path));
        }
        Ok(user)
    }
}

/// What a restore would overwrite though no snapshot shows it.
struct Unseen {
    files: Vec<PathBuf>,
    /// Folders where the checkpoint has a file, holding something a snapshot leaves out.
    folders: BTreeSet<PathBuf>,
}

/// `path` without regard to case.
fn fold(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// The files of `changed` that look new but may only have stopped being ignored, because a `.gitignore` above them
/// changed too.
fn perhaps_ignored_before(changed: &[(u8, PathBuf)]) -> Vec<PathBuf> {
    let rules: BTreeSet<&Path> = changed
        .iter()
        .filter(|(_, path)| path.file_name().is_some_and(|name| name == ".gitignore"))
        .filter_map(|(_, path)| path.parent())
        .collect();
    changed
        .iter()
        .filter(|(status, path)| *status == b'A' && path.ancestors().skip(1).any(|dir| rules.contains(dir)))
        .map(|(_, path)| path.clone())
        .collect()
}
