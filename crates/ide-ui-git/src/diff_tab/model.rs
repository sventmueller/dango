//! What the diff tab knows without AppKit: the keys of its tabs, when it reads again and the text it copies.

use std::path::Path;

use ide_git::{ChangedFile, CommitId, EntryKind, FileDiff, FileState, Hunk, Line, LineKind, StatusEntry};

use super::Version;
use crate::diff_view::{self, Row};
use crate::inline::{Inline, Mark};
use crate::lines::cells::marker;
use crate::lines::model::{Columns, Room, Side};
use crate::work::Source;
use ide_ui_common::reading::{Ended, Reading, Ticket};
use splat_i18n::tf;

/// The diff on view, its rows and where reading and changing it stand.
#[derive(Default)]
pub(crate) struct State {
    pub(crate) diff: Option<FileDiff>,
    /// The marks inside the lines of `diff`, made with it on the git lane.
    pub(crate) inline: Inline,
    pub(crate) rows: Vec<Row>,
    columns: Columns,
    /// The reads of the diff, one at a time and each for the trust and the place of its time.
    reading: Reading<Source>,
    busy: bool,
    loaded: bool,
    /// The version of a file's history that the diff on view is of, or the word of its failed read.
    of: Option<Version>,
    /// The last read failed, which the tab says until one succeeds.
    failed: bool,
    /// What the last read that came to its end was of.
    read: Option<Source>,
    /// The repository changed while the tab was out of view, so the diff is read once it shows.
    stale: bool,
}

impl State {
    /// A read of `source` that starts now; while one runs, another follows it instead.
    pub(crate) fn begin_load(&mut self, source: Source) -> Option<Ticket<Source>> {
        self.stale = false;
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
            Ended::Current { again } => {
                self.read = Some(ticket.source().clone());
                Some(again)
            }
        }
    }

    /// The repository changed; whether the diff is to be read now. One of a commit or a stash entry, which is
    /// `settled`, needs no other read once the one of `asked` from `source` runs or arrived; any other is read, and
    /// noted as stale while the tab does not show.
    pub(crate) fn changed(&mut self, settled: bool, asked: Option<&Version>, source: &Source, shows: bool) -> bool {
        let arrived = self.loaded && !self.failed && self.of.as_ref() == asked && self.read.as_ref() == Some(source);
        if settled && (self.is_loading() || arrived) {
            return false;
        }
        self.stale = !shows;
        shows
    }

    pub(crate) fn is_stale(&self) -> bool {
        self.stale
    }

    pub(crate) fn is_loading(&self) -> bool {
        self.reading.is_running()
    }

    /// Whether the last read failed and none runs that could make up for it.
    pub(crate) fn wants_read(&self) -> bool {
        self.failed && !self.is_loading()
    }

    /// Whether the tab says that the last read failed.
    pub(crate) fn has_failed(&self) -> bool {
        self.failed
    }

    /// A read of the version `asked` succeeded; whether the word of a failed one is over.
    pub(crate) fn arrived(&mut self, asked: Option<Version>) -> bool {
        self.of = asked;
        std::mem::take(&mut self.failed)
    }

    /// A read of the version `asked` failed or never ran; whether that took the diff off view, which was of another.
    pub(crate) fn missed(&mut self, asked: Option<Version>) -> bool {
        self.failed = true;
        if self.of == asked {
            return false;
        }
        self.of = asked;
        self.loaded = false;
        self.diff = None;
        self.inline = Inline::default();
        self.build_rows();
        true
    }

    /// Takes `diff` as the one on view; `false` when it is the one already shown, which leaves the table as it is.
    pub(crate) fn show(&mut self, diff: Option<FileDiff>, inline: Inline) -> bool {
        if self.loaded && self.diff == diff {
            return false;
        }
        self.loaded = true;
        self.diff = diff;
        self.inline = inline;
        self.build_rows();
        true
    }

    fn build_rows(&mut self) {
        self.rows = self
            .diff
            .as_ref()
            .map(|diff| diff_view::rows(diff, self.columns, &self.inline))
            .unwrap_or_default();
    }

    /// Lays the lines out in `columns`; the row that now shows the first line the row `top` did.
    pub(crate) fn relined(&mut self, columns: Columns, top: usize) -> Option<usize> {
        let kept = self.rows.get(top).map(|row| row.first());
        self.columns = columns;
        self.build_rows();
        let (hunk, line) = kept?;
        self.rows.iter().position(|row| row.shows(hunk, line))
    }

    pub(crate) fn mark(&self, row: isize) -> Option<&Mark> {
        let Some(Row::Line(hunk, line)) = self.row(row) else {
            return None;
        };
        self.inline.get(hunk, line)
    }

    /// The line on `side` of `row` in two columns, with its marks.
    pub(crate) fn beside(&self, row: usize, side: Side) -> Option<(&Line, Option<&Mark>)> {
        let Some(Row::Pair(hunk, pair)) = self.rows.get(row) else {
            return None;
        };
        let line = pair.line(side)?;
        let shown = self.diff.as_ref()?.hunks.get(*hunk)?.lines.get(line)?;
        Some((shown, self.inline.get(*hunk, line)))
    }

    /// The rows of two columns with the room their texts take.
    pub(crate) fn rooms(&self) -> impl Iterator<Item = (usize, Room)> {
        self.rows.iter().enumerate().filter_map(|(index, row)| match row {
            Row::Pair(_, pair) => Some((index, pair.room())),
            Row::Hunk(_) | Row::Line(..) => None,
        })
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

    /// The diff on view and the place in it of `asked`, the hunk the user confirmed to discard, which may have moved;
    /// `None` once it changed or while another hunk action runs.
    pub(crate) fn begin_discard(&mut self, asked: &Hunk) -> Option<(FileDiff, usize)> {
        let index = (self.diff.as_ref()?.hunks.iter()).position(|hunk| same_change(hunk, asked))?;
        Some((self.begin_hunk()?, index))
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

    /// The rows `selected` picks, one per line, lines with their markers and hunks as their headers; in the order of
    /// the unified view also in two columns, so what is copied reads the same.
    pub(crate) fn selection_text(&self, selected: impl Fn(usize) -> bool) -> String {
        let Some(diff) = self.diff.as_ref() else {
            return String::new();
        };
        let mut picked: Vec<(usize, Option<usize>)> = Vec::new();
        for (row, entry) in self.rows.iter().enumerate() {
            if !selected(row) {
                continue;
            }
            match *entry {
                Row::Hunk(hunk) => picked.push((hunk, None)),
                Row::Line(hunk, line) => picked.push((hunk, Some(line))),
                Row::Pair(hunk, pair) => picked.extend(pair.lines().map(|line| (hunk, Some(line)))),
            }
        }
        picked.sort_unstable();
        let mut text = String::new();
        for (hunk, line) in picked {
            let hunk = &diff.hunks[hunk];
            match line {
                None => text.push_str(&diff_view::hunk_title(hunk)),
                Some(line) => {
                    let line = &hunk.lines[line];
                    text.push_str(marker(line.kind));
                    text.push_str(&line.text());
                }
            }
            text.push('\n');
        }
        text
    }
}

/// Whether `a` and `b` change the same old lines in the same way, wherever that ends up in the new file.
fn same_change(a: &Hunk, b: &Hunk) -> bool {
    a.old_start == b.old_start
        && a.old_count == b.old_count
        && a.lines.len() == b.lines.len()
        && a.lines.iter().zip(&b.lines).all(|(a, b)| {
            (a.kind, a.old_number, a.missing_newline, &a.content)
                == (b.kind, b.old_number, b.missing_newline, &b.content)
        })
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

pub(crate) fn commit_key(hash: &CommitId, path: &Path) -> String {
    format!("diff:commit:{hash}:{}", path.display())
}

pub(crate) fn stash_key(hash: &CommitId, path: &Path) -> String {
    format!("diff:stash:{hash}:{}", path.display())
}

/// What the header says the diff of `file` in the commit `hash` is of: the commit, with the names the file had there
/// where they are not `path`, its name now.
pub(crate) fn version_side(hash: &CommitId, file: &ChangedFile, path: &Path) -> String {
    let commit = tf("Commit {}", &[&short(hash)]);
    match &file.from {
        Some(from) => format!("{commit} · {} → {}", from.display(), file.path.display()),
        None if file.path != path => format!("{commit} · {}", file.path.display()),
        None => commit,
    }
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
