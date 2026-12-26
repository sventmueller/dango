//! The review's state and what the user's clicks change in it, without AppKit; the view reloads the rows it names.

use std::path::PathBuf;

use ide_git::{Line, LineKind};

use super::model::{self, ReviewFile, Row, Shown};
use crate::inline::{Inline, Mark};
use crate::lines::model::{Columns, Room, Side};

pub(crate) struct State {
    pub(crate) files: Vec<ReviewFile>,
    /// The marks inside the lines of each file, by its index; empty while they are being made.
    pub(crate) inline: Vec<Inline>,
    pub(crate) rows: Vec<Row>,
    pub(crate) shown: Shown,
    pub(crate) enabled: bool,
    columns: Columns,
}

impl Default for State {
    fn default() -> State {
        State {
            files: vec![],
            inline: vec![],
            rows: vec![],
            shown: Shown::default(),
            enabled: true,
            columns: Columns::default(),
        }
    }
}

impl State {
    /// Takes `files`; whether only their flags changed, which keeps the rows. Otherwise the rows are built anew,
    /// keeping what the user opened and shut of files still there.
    pub(crate) fn update(&mut self, files: Vec<ReviewFile>) -> bool {
        let same = model::same_shape(&self.files, &files);
        if !same {
            self.shown = self.shown.carried(&self.files, &files);
            self.inline.clear();
            self.rows = model::rows(&files, &self.shown, self.columns, &self.inline);
        }
        self.files = files;
        same
    }

    /// Takes the marks inside the lines of each file, by its index. In two columns the rows may change with them, as
    /// a moved line stands alone, and are built anew.
    pub(crate) fn mark_lines(&mut self, marks: Vec<Inline>) {
        self.inline = marks;
        if self.columns == Columns::Two {
            self.build_rows();
        }
    }

    fn build_rows(&mut self) {
        self.rows = model::rows(&self.files, &self.shown, self.columns, &self.inline);
    }

    /// Lays the lines out in `columns`; the row that now shows the first line the row `top` did.
    pub(crate) fn relined(&mut self, columns: Columns, top: usize) -> Option<usize> {
        let kept = self.rows.get(top).map(|row| row.first());
        self.columns = columns;
        self.build_rows();
        let kept = kept?;
        self.rows.iter().position(|row| row.shows(kept))
    }

    /// The line on `side` of `row` in two columns, with its marks.
    pub(crate) fn beside(&self, row: usize, side: Side) -> Option<(&Line, Option<&Mark>)> {
        let Some(Row::Pair(f, h, pair)) = self.rows.get(row) else {
            return None;
        };
        let line = pair.line(side)?;
        let shown = self.files.get(*f)?.diff.hunks.get(*h)?.lines.get(line)?;
        Some((shown, self.inline.get(*f).and_then(|marks| marks.get(*h, line))))
    }

    /// The rows of two columns with the room their texts take.
    pub(crate) fn rooms(&self) -> impl Iterator<Item = (usize, Room)> {
        self.rows.iter().enumerate().filter_map(|(index, row)| match row {
            Row::Pair(_, _, pair) => Some((index, pair.room())),
            _ => None,
        })
    }

    /// Lets the user change what is kept and looked through, or not; whether that changed.
    pub(crate) fn set_enabled(&mut self, enabled: bool) -> bool {
        let changed = self.enabled != enabled;
        self.enabled = enabled;
        changed
    }

    /// Whether every file is marked as looked through.
    pub(crate) fn all_viewed(&self) -> bool {
        self.files.iter().all(|f| f.viewed)
    }

    pub(crate) fn row(&self, row: isize) -> Option<Row> {
        usize::try_from(row).ok().and_then(|r| self.rows.get(r).copied())
    }

    /// The kind of the line at `row`; `None` for any other row.
    pub(crate) fn line_kind(&self, row: isize) -> Option<LineKind> {
        let Some(Row::Line(f, h, l)) = self.row(row) else {
            return None;
        };
        Some(self.files.get(f)?.diff.hunks.get(h)?.lines.get(l)?.kind)
    }

    /// The marks of the line at `row`.
    pub(crate) fn mark(&self, row: isize) -> Option<&Mark> {
        let Some(Row::Line(f, h, l)) = self.row(row) else {
            return None;
        };
        self.inline.get(f)?.get(h, l)
    }

    /// The text of note `n` of hunk `h` of file `f`.
    pub(crate) fn note(&self, f: usize, h: usize, n: usize) -> Option<&str> {
        self.files.get(f)?.hunks.get(h)?.notes.get(n).map(String::as_str)
    }

    /// Builds the rows anew; the first row that changed, how many went from there and how many came instead.
    pub(crate) fn relayout(&mut self) -> (usize, usize, usize) {
        let before = std::mem::take(&mut self.rows);
        self.build_rows();
        model::changed_span(&before, &self.rows)
    }

    /// Keeps or drops the hunk numbered `ordinal` across all files; its id, unless the review is disabled or has no
    /// such hunk.
    pub(crate) fn toggle_hunk(&mut self, ordinal: usize, accepted: bool) -> Option<String> {
        if !self.enabled {
            return None;
        }
        let (f, h) = model::at_ordinal(&self.files, ordinal)?;
        let hunk = self.files.get_mut(f)?.hunks.get_mut(h)?;
        if hunk.locked {
            return None;
        }
        hunk.accepted = accepted;
        Some(hunk.id.clone())
    }

    /// Whether `row` is the header of the hunk numbered `ordinal`.
    pub(crate) fn is_ordinal(&self, row: Row, ordinal: usize) -> bool {
        match row {
            Row::Hunk(f, h) => model::ordinal(&self.files, f, h) == ordinal,
            Row::Notice(f) => {
                self.files.get(f).is_some_and(|file| model::slots(file) == 1)
                    && model::ordinal(&self.files, f, 0) == ordinal
            }
            _ => false,
        }
    }

    /// The file and the hunk `row` belongs to, for a row of a hunk.
    pub(crate) fn hunk_at(&self, row: isize) -> Option<(usize, usize)> {
        match self.row(row)? {
            Row::Hunk(f, h)
            | Row::Note(f, h, _)
            | Row::Line(f, h, _)
            | Row::Pair(f, h, _)
            | Row::More(f, h)
            | Row::Excerpt(f, h) => Some((f, h)),
            Row::File(_) | Row::Notice(_) => None,
        }
    }

    /// Shows hunk `h` of file `f` as an excerpt in place of its lines, or its lines again; the file's path, unless
    /// there is no such hunk. The rows are left for [`State::relayout`].
    pub(crate) fn set_excerpt(&mut self, f: usize, h: usize, open: bool) -> Option<PathBuf> {
        let file = self.files.get(f)?;
        file.diff.hunks.get(h)?;
        let key = (file.path().to_path_buf(), h);
        if open {
            self.shown.excerpts.insert(key.clone());
        } else {
            self.shown.excerpts.remove(&key);
        }
        Some(key.0)
    }

    /// Whether hunk `h` of file `f` shows as an excerpt.
    pub(crate) fn has_excerpt(&self, f: usize, h: usize) -> bool {
        self.files
            .get(f)
            .is_some_and(|file| self.shown.excerpts.contains(&(file.path().to_path_buf(), h)))
    }

    /// Marks file `f` as looked through, which shuts it, or takes that back, which opens it; its path, unless the
    /// review is disabled or has no such file. The rows are left for [`State::relayout`].
    pub(crate) fn mark_viewed(&mut self, f: usize, viewed: bool) -> Option<PathBuf> {
        if !self.enabled {
            return None;
        }
        let file = self.files.get_mut(f)?;
        file.viewed = viewed;
        let path = file.path().to_path_buf();
        self.set_collapsed(path.clone(), viewed);
        Some(path)
    }

    /// Opens or shuts file `f`; whether there is one. The rows are left for [`State::relayout`].
    pub(crate) fn set_open(&mut self, f: usize, open: bool) -> bool {
        let Some(path) = self.files.get(f).map(|file| file.path().to_path_buf()) else {
            return false;
        };
        self.set_collapsed(path, !open);
        true
    }

    /// Shows all lines of the long hunk numbered `ordinal`; whether there is one. The rows are left for
    /// [`State::relayout`].
    pub(crate) fn show_full(&mut self, ordinal: usize) -> bool {
        let Some((f, h)) = model::at_ordinal(&self.files, ordinal) else {
            return false;
        };
        let Some(path) = self.files.get(f).map(|file| file.path().to_path_buf()) else {
            return false;
        };
        self.shown.full.insert((path, h));
        true
    }

    /// Where the header of file `f` is among the rows.
    pub(crate) fn header_of(&self, f: usize) -> Option<usize> {
        self.rows.iter().position(|r| *r == Row::File(f))
    }

    fn set_collapsed(&mut self, path: PathBuf, collapsed: bool) {
        if collapsed {
            self.shown.collapsed.insert(path);
        } else {
            self.shown.collapsed.remove(&path);
        }
    }
}

#[cfg(test)]
mod tests;
