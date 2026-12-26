//! The review of a finished turn (E356), without a window: the turn's files with their parts (see
//! [`ide_git::parts_of`]), which the user keeps or marks to take back, the parts already taken back with what brings
//! them back, and those that no longer fit because their file changed since the turn.

use std::path::{Path, PathBuf};

use ide_core::explain::Explained;
use ide_git::{Checkpoint, Checkpoints, FileDiff, Rejection, parts_of, per_hunk};
use splat_i18n::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartState {
    /// It stays; it could be taken back.
    Kept,
    /// It stays, and its file changed since the turn so that it no longer can be taken back.
    Stuck,
    /// The user marked it to be taken back.
    Marked,
    /// It was taken back.
    Rejected,
}

/// What the review shows of one hunk of a file's diff, or of a file without hunks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The part's name, handed back when the user changes it.
    pub id: String,
    /// Whether its checkbox shows it kept.
    pub accepted: bool,
    /// Whether the checkbox cannot change.
    pub locked: bool,
    /// What the review says about it beside its lines.
    pub notes: Vec<String>,
}

/// The parts one rejection took back: the file's index and the parts.
type Taken = (usize, Vec<usize>, Rejection);

/// The review of the turn `checkpoint` started and ended.
#[derive(Debug, Clone)]
pub struct TurnReview {
    checkpoint: Checkpoint,
    files: Vec<FileDiff>,
    parts: Vec<Vec<PartState>>,
    /// The rejections of each time the user took parts back, the latest last.
    undo: Vec<Vec<Taken>>,
}

impl TurnReview {
    /// The review of `files`, the turn diff of `checkpoint`, where `fits` tells for each part of each file whether it
    /// can be taken back now, as [`Checkpoints::rejectable`] does.
    pub fn new(checkpoint: Checkpoint, files: Vec<FileDiff>, fits: &[Vec<bool>]) -> TurnReview {
        let parts = files
            .iter()
            .enumerate()
            .map(|(f, diff)| (0..parts_of(diff)).map(|p| fitting(fits, f, p)).collect())
            .collect();
        TurnReview {
            checkpoint,
            files,
            parts,
            undo: Vec::new(),
        }
    }

    pub fn checkpoint(&self) -> &Checkpoint {
        &self.checkpoint
    }

    pub fn files(&self) -> &[FileDiff] {
        &self.files
    }

    pub fn state(&self, f: usize, p: usize) -> Option<PartState> {
        self.parts.get(f)?.get(p).copied()
    }

    /// What the review shows for each hunk of file `f`, or for the file as a whole when it has no hunks; a file that
    /// is one part shows the same entry at each of its hunks.
    pub fn entries(&self, f: usize) -> Vec<Entry> {
        let Some(diff) = self.files.get(f) else {
            return Vec::new();
        };
        let shown = diff.hunks.len().max(1);
        (0..shown)
            .map(|h| {
                let p = if per_hunk(diff) { h } else { 0 };
                let state = self.state(f, p).unwrap_or(PartState::Stuck);
                let note = match state {
                    PartState::Rejected => Some(t("Verworfen.")),
                    PartState::Stuck => Some(t("Seit dem Zug geändert: lässt sich nicht mehr verwerfen.")),
                    PartState::Kept | PartState::Marked => None,
                };
                Entry {
                    id: part_id(f, p),
                    accepted: matches!(state, PartState::Kept | PartState::Stuck),
                    locked: matches!(state, PartState::Stuck | PartState::Rejected),
                    notes: note.map(str::to_string).into_iter().collect(),
                }
            })
            .collect()
    }

    /// Keeps the part named `id`, or marks it to be taken back; whether it could, which a part taken back or no longer
    /// fitting cannot.
    pub fn toggle(&mut self, id: &str, accepted: bool) -> bool {
        let Some((f, p)) = parse_id(id) else { return false };
        let Some(state) = self.parts.get_mut(f).and_then(|parts| parts.get_mut(p)) else {
            return false;
        };
        match (*state, accepted) {
            (PartState::Kept, false) => *state = PartState::Marked,
            (PartState::Marked, true) => *state = PartState::Kept,
            _ => return false,
        }
        true
    }

    /// The parts marked to be taken back, by file index.
    pub fn marked(&self) -> Vec<(usize, Vec<usize>)> {
        self.parts
            .iter()
            .enumerate()
            .filter_map(|(f, parts)| {
                let marked: Vec<usize> = (parts.iter().enumerate())
                    .filter(|(_, s)| **s == PartState::Marked)
                    .map(|(p, _)| p)
                    .collect();
                (!marked.is_empty()).then_some((f, marked))
            })
            .collect()
    }

    /// The files below `root` that taking back the marked parts would change, among `unsaved`, the files open with
    /// unsaved changes; the review asks before it writes any of them. Paths that differ only by a link are the same.
    pub fn unsaved_among(&self, root: &Path, unsaved: &[PathBuf]) -> Vec<PathBuf> {
        let touched: Vec<&Path> = (self.marked().iter())
            .filter_map(|(f, _)| self.files.get(*f))
            .flat_map(|diff| [&diff.old_path, &diff.new_path])
            .flatten()
            .map(PathBuf::as_path)
            .collect();
        among(root, &touched, unsaved)
    }

    /// The files below `root` that the next undo would change, among `unsaved`, the files open with unsaved changes.
    pub fn unsaved_to_undo(&self, root: &Path, unsaved: &[PathBuf]) -> Vec<PathBuf> {
        let touched: Vec<PathBuf> = self.to_undo().iter().flat_map(Rejection::paths).collect();
        let touched: Vec<&Path> = touched.iter().map(PathBuf::as_path).collect();
        among(root, &touched, unsaved)
    }

    /// Keeps the marked parts of the files that touch one of `paths`, files below `root`, as when the user takes back
    /// the rest without the files open with unsaved changes.
    pub fn keep_files(&mut self, root: &Path, paths: &[PathBuf]) {
        let paths: Vec<PathBuf> = paths.iter().map(|path| canonical(path)).collect();
        for (diff, parts) in self.files.iter().zip(self.parts.iter_mut()) {
            let touches = [&diff.old_path, &diff.new_path]
                .into_iter()
                .flatten()
                .any(|path| paths.contains(&canonical(&root.join(path))));
            if touches {
                for state in parts.iter_mut().filter(|s| **s == PartState::Marked) {
                    *state = PartState::Kept;
                }
            }
        }
    }

    /// Takes the outcome of taking back the marked parts in: those taken back with their rejections, which one undo
    /// brings back together, and those that no longer fitted, which stay.
    pub fn took_back(&mut self, outcome: Vec<(usize, Vec<usize>, Result<Rejection, Explained>)>) {
        let mut batch = Vec::new();
        for (f, parts, result) in outcome {
            let now = if result.is_ok() {
                PartState::Rejected
            } else {
                PartState::Stuck
            };
            for &p in &parts {
                // A part taken back stays so; a second attempt that failed for it changes nothing.
                if let Some(state) = self.parts.get_mut(f).and_then(|s| s.get_mut(p))
                    && *state != PartState::Rejected
                {
                    *state = now;
                }
            }
            if let Ok(rejection) = result {
                batch.push((f, parts, rejection));
            }
        }
        if !batch.is_empty() {
            self.undo.push(batch);
        }
    }

    /// Whether a rejection can be undone.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// The rejections the next undo brings back, latest first.
    pub fn to_undo(&self) -> Vec<Rejection> {
        self.undo
            .last()
            .map(|batch| batch.iter().rev().map(|(_, _, r)| r.clone()).collect())
            .unwrap_or_default()
    }

    /// Takes the outcome of the undo of `sent`, what [`TurnReview::to_undo`] gave, in, one result each in its order:
    /// parts brought back are kept again, those that could not be stay taken back. An answer for rejections no longer
    /// waiting to be undone changes nothing.
    pub fn undone(&mut self, sent: &[Rejection], results: &[Result<(), Explained>]) {
        let Some(at) = self
            .undo
            .iter()
            .rposition(|batch| batch.len() == sent.len() && batch.iter().rev().map(|(_, _, r)| r).eq(sent.iter()))
        else {
            return;
        };
        let batch = self.undo.remove(at);
        let mut left = Vec::new();
        for ((f, parts, rejection), result) in batch.into_iter().rev().zip(results) {
            if result.is_ok() {
                for &p in &parts {
                    if let Some(state) = self.parts.get_mut(f).and_then(|s| s.get_mut(p)) {
                        *state = PartState::Kept;
                    }
                }
            } else {
                left.push((f, parts, rejection));
            }
        }
        if !left.is_empty() {
            left.reverse();
            self.undo.insert(at, left);
        }
    }

    /// The lines, counted from 1, of hunk `h` of file `f` in the file as it is now, for an excerpt: later by what the
    /// rejected hunks above it took away. `None` for a part taken back or one whose file changed since the turn, whose
    /// lines are not where the turn left them.
    pub fn excerpt_lines(&self, f: usize, h: usize) -> Option<std::ops::Range<usize>> {
        let diff = self.files.get(f)?;
        let hunk = diff.hunks.get(h)?;
        let part = if per_hunk(diff) { h } else { 0 };
        if !matches!(self.state(f, part)?, PartState::Kept | PartState::Marked) {
            return None;
        }
        let mut shift: i64 = 0;
        if per_hunk(diff) {
            for (j, above) in diff.hunks.iter().enumerate().take(h) {
                if self.state(f, j) == Some(PartState::Rejected) {
                    shift += i64::from(above.old_count) - i64::from(above.new_count);
                }
            }
        }
        let start = usize::try_from(i64::from(hunk.new_start) + shift).ok()?;
        Some(start..start + usize::try_from(hunk.new_count).ok()?)
    }

    /// Takes in which parts fit now, as after the files changed: kept parts that no longer fit are stuck, stuck ones
    /// that fit again are kept; marked and rejected parts stay.
    pub fn refit(&mut self, fits: &[Vec<bool>]) {
        for (f, parts) in self.parts.iter_mut().enumerate() {
            for (p, state) in parts.iter_mut().enumerate() {
                if matches!(state, PartState::Kept | PartState::Stuck) {
                    *state = fitting(fits, f, p);
                }
            }
        }
    }
}

/// Those of `unsaved` that are one of `touched`, paths below `root`, also where the two name a file by different links.
fn among(root: &Path, touched: &[&Path], unsaved: &[PathBuf]) -> Vec<PathBuf> {
    let touched: Vec<PathBuf> = touched.iter().map(|path| canonical(&root.join(path))).collect();
    unsaved
        .iter()
        .filter(|path| touched.contains(&canonical(path)))
        .cloned()
        .collect()
}

/// `path` with its links resolved, as far as it exists: a removed file by its folder's real path.
fn canonical(path: &Path) -> PathBuf {
    if let Ok(real) = path.canonicalize() {
        return real;
    }
    match (
        path.parent().and_then(|parent| parent.canonicalize().ok()),
        path.file_name(),
    ) {
        (Some(parent), Some(name)) => parent.join(name),
        _ => path.to_path_buf(),
    }
}

fn fitting(fits: &[Vec<bool>], f: usize, p: usize) -> PartState {
    if fits.get(f).and_then(|parts| parts.get(p)).copied().unwrap_or(false) {
        PartState::Kept
    } else {
        PartState::Stuck
    }
}

fn part_id(f: usize, p: usize) -> String {
    format!("{f}:{p}")
}

fn parse_id(id: &str) -> Option<(usize, usize)> {
    let (f, p) = id.split_once(':')?;
    Some((f.parse().ok()?, p.parse().ok()?))
}

/// Takes back `marked` of the turn diff `files` of `checkpoint`, file by file; on a worker thread.
pub fn take_back(
    checkpoints: &Checkpoints,
    checkpoint: &Checkpoint,
    files: &[FileDiff],
    marked: Vec<(usize, Vec<usize>)>,
) -> Vec<(usize, Vec<usize>, Result<Rejection, Explained>)> {
    marked
        .into_iter()
        .filter_map(|(f, parts)| {
            let diff = files.get(f)?;
            let result = checkpoints
                .reject(checkpoint, diff, &parts)
                .inspect_err(|error| ide_core::diag::report("taking back a part of a turn", error))
                .map_err(|error| Explained::of(&error));
            Some((f, parts, result))
        })
        .collect()
}

/// Brings back `rejections` in their order; on a worker thread.
pub fn bring_back(checkpoints: &Checkpoints, rejections: &[Rejection]) -> Vec<Result<(), Explained>> {
    rejections
        .iter()
        .map(|rejection| {
            checkpoints
                .undo_rejection(rejection)
                .map_err(|error| Explained::of(&error))
        })
        .collect()
}

#[cfg(test)]
mod tests;
