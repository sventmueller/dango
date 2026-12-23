//! What the diff tab knows without AppKit: the keys of its tabs, when it reads again and the text it copies.

use std::path::Path;

use ide_git::{CommitId, EntryKind, FileDiff, FileState, LineKind, StatusEntry};

use crate::diff_view::{self, Row};
use crate::inline::{Inline, Mark};
use crate::work::Source;
use ide_ui_common::reading::{Ended, Reading, Ticket};

/// The diff on view, its rows and where reading and changing it stand.
#[derive(Default)]
pub(crate) struct State {
    pub(crate) diff: Option<FileDiff>,
    /// The marks inside the lines of `diff`, made with it on the git lane.
    pub(crate) inline: Inline,
    pub(crate) rows: Vec<Row>,
    /// The reads of the diff, one at a time and each for the trust and the place of its time.
    reading: Reading<Source>,
    busy: bool,
    loaded: bool,
}

impl State {
    /// A read of `source` that starts now; while one runs, another follows it instead.
    pub(crate) fn begin_load(&mut self, source: Source) -> Option<Ticket<Source>> {
        self.reading.point_at(source);
        self.reading.begin()
    }

    /// The read that [`State::begin_load`] started could not be queued.
    pub(crate) fn load_not_queued(&mut self) {
        self.reading.abandon();
    }

    /// The read `ticket` is over, with `now` what a read would be of by now; `None` where its answer is dropped, else
    /// whether another one was asked for since.
    pub(crate) fn end_load(&mut self, ticket: &Ticket<Source>, now: Source) -> Option<bool> {
        match self.reading.end_at(ticket, now) {
            Ended::Stale => None,
            Ended::Current { again } => Some(again),
        }
    }

    pub(crate) fn is_loading(&self) -> bool {
        self.reading.is_running()
    }

    /// Takes `diff` as the one on view; `false` when it is the one already shown, which leaves the table as it is.
    pub(crate) fn show(&mut self, diff: Option<FileDiff>, inline: Inline) -> bool {
        if self.loaded && self.diff == diff {
            return false;
        }
        self.loaded = true;
        self.rows = diff.as_ref().map(diff_view::rows).unwrap_or_default();
        self.diff = diff;
        self.inline = inline;
        true
    }

    /// The marks of the line at `row`.
    pub(crate) fn mark(&self, row: isize) -> Option<&Mark> {
        let Some(Row::Line(hunk, line)) = self.row(row) else {
            return None;
        };
        self.inline.get(hunk, line)
    }

    /// The diff a hunk action works on, unless one runs already or there is no diff.
    pub(crate) fn begin_hunk(&mut self) -> Option<FileDiff> {
        if self.busy {
            return None;
        }
        let diff = self.diff.clone()?;
        self.busy = true;
        Some(diff)
    }

    /// The hunk action is over, or could not be queued.
    pub(crate) fn end_hunk(&mut self) {
        self.busy = false;
    }

    pub(crate) fn row(&self, row: isize) -> Option<Row> {
        usize::try_from(row).ok().and_then(|r| self.rows.get(r).copied())
    }

    /// The kind of the line at `row`; `None` for a hunk header.
    pub(crate) fn line_kind(&self, row: isize) -> Option<LineKind> {
        let Some(Row::Line(hunk, line)) = self.row(row) else {
            return None;
        };
        Some(self.diff.as_ref()?.hunks.get(hunk)?.lines.get(line)?.kind)
    }

    /// The rows `selected` picks, one per line, lines with their markers and hunks as their headers.
    pub(crate) fn selection_text(&self, selected: impl Fn(usize) -> bool) -> String {
        let Some(diff) = self.diff.as_ref() else {
            return String::new();
        };
        let mut text = String::new();
        for (row, entry) in self.rows.iter().enumerate() {
            if !selected(row) {
                continue;
            }
            match *entry {
                Row::Hunk(index) => text.push_str(&diff_view::hunk_title(&diff.hunks[index])),
                Row::Line(hunk, line) => {
                    let line = &diff.hunks[hunk].lines[line];
                    text.push_str(diff_view::marker(line.kind));
                    text.push_str(&line.text());
                }
            }
            text.push('\n');
        }
        text
    }
}

/// The key of the tab that shows `path`'s staged or unstaged changes.
pub(crate) fn key(path: &Path, staged: bool) -> String {
    format!("diff:{}:{}", if staged { "staged" } else { "unstaged" }, path.display())
}

/// The key of the tab that shows what the worktree at `tree` changed in `path`.
#[cfg(feature = "worktrees")]
pub(crate) fn since_key(tree: &Path, path: &Path) -> String {
    format!("diff:since:{}:{}", tree.display(), path.display())
}

/// The key of the tab that shows what the commit `hash` changed in `path`.
pub(crate) fn commit_key(hash: &CommitId, path: &Path) -> String {
    format!("diff:commit:{hash}:{}", path.display())
}

/// The key of the tab that shows what the stash entry `hash` changed in `path`.
pub(crate) fn stash_key(hash: &CommitId, path: &Path) -> String {
    format!("diff:stash:{hash}:{}", path.display())
}

/// The name a tab of `path` carries: its file name, or the whole path when it has none.
pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// The first seven characters of `hash`, as git abbreviates it.
pub(crate) fn short(hash: &CommitId) -> String {
    hash.as_str().chars().take(7).collect()
}

/// Whether `entry` has a diff on its staged or unstaged side; untracked and conflicted files list theirs unstaged.
pub(crate) fn has_side(entry: &StatusEntry, staged: bool) -> bool {
    let side = if staged { entry.index } else { entry.worktree };
    let listed = !staged && matches!(entry.kind, EntryKind::Untracked | EntryKind::Unmerged(_));
    side != FileState::Unmodified || listed
}

#[cfg(test)]
mod tests;
