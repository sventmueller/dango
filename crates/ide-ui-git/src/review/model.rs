//! What the review shows, without AppKit: its input and the rows of its table.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ide_git::{Change, FileDiff, Hunk, LineKind};

use crate::inline::Inline;
use crate::lines::model::{Columns, Pair, pairs};
use crate::lines::room;

/// How many lines of a hunk show before the rest waits behind a button.
pub(crate) const HUNK_CAP: usize = 300;

/// One file of the diff under review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewFile {
    pub(crate) diff: FileDiff,
    /// One entry for each hunk of `diff`, in their order; a hunk without one shows without its checkbox.
    pub(crate) hunks: Vec<ReviewHunk>,
    /// Whether the reviewer marked the file as looked through.
    pub(crate) viewed: bool,
}

impl ReviewFile {
    /// The file of `diff` with an entry for each of its hunks, in their order, and whether it was looked through.
    pub fn new(diff: FileDiff, hunks: Vec<ReviewHunk>, viewed: bool) -> ReviewFile {
        ReviewFile { diff, hunks, viewed }
    }

    pub fn hunks(&self) -> &[ReviewHunk] {
        &self.hunks
    }

    /// The path after, or before for a deleted file.
    pub fn path(&self) -> &Path {
        self.diff.path()
    }
}

/// A hunk's state in the review.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReviewHunk {
    /// The caller's name for the hunk, handed back with each change of it.
    pub(crate) id: String,
    /// Whether the hunk stays when the order is accepted; otherwise it is discarded.
    pub(crate) accepted: bool,
    /// The checker's findings about the hunk's lines, each a line of plain text with its severity in words.
    pub(crate) notes: Vec<String>,
    /// Whether its checkbox shows its state without letting the user change it.
    pub(crate) locked: bool,
}

impl ReviewHunk {
    /// The hunk the caller names `id`, kept or not, with the checker's `notes` about it.
    pub fn new(id: String, accepted: bool, notes: Vec<String>) -> ReviewHunk {
        ReviewHunk {
            id,
            accepted,
            notes,
            locked: false,
        }
    }

    /// The hunk with its checkbox shown but not to be changed, as for a hunk that can no longer be taken back.
    #[must_use]
    pub fn with_locked(mut self, locked: bool) -> ReviewHunk {
        self.locked = locked;
        self
    }

    /// Whether its checkbox cannot be changed.
    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// The caller's name for it.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Whether it stays when the order is accepted.
    pub fn accepted(&self) -> bool {
        self.accepted
    }
}

/// A row of the review's table; the numbers are a file's, a hunk's in it, and a note's or a line's in that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Row {
    File(usize),
    /// A file without lines to show, such as a binary one.
    Notice(usize),
    Hunk(usize, usize),
    Note(usize, usize, usize),
    Line(usize, usize, usize),
    /// Lines of a hunk side by side, in two columns.
    Pair(usize, usize, Pair),
    /// The lines of a long hunk past [`HUNK_CAP`].
    More(usize, usize),
    /// The hunk opened as an editable excerpt of its file in place of its lines.
    Excerpt(usize, usize),
}

impl Row {
    /// Whether the row spans the table instead of filling its columns.
    pub(crate) fn spans(self) -> bool {
        !matches!(self, Row::Line(..) | Row::Pair(..))
    }

    /// The row as the unified view shows it: of lines side by side the first.
    pub(crate) fn first(self) -> Row {
        match self {
            Row::Pair(f, h, pair) => pair.lines().next().map_or(self, |line| Row::Line(f, h, line)),
            _ => self,
        }
    }

    /// Whether the row shows what `row` does, one of the unified view.
    pub(crate) fn shows(self, row: Row) -> bool {
        match (self, row) {
            (Row::Pair(f, h, pair), Row::Line(of, oh, line)) => (f, h) == (of, oh) && pair.lines().any(|l| l == line),
            _ => self == row,
        }
    }
}

/// What the user opened and shut, which outlives a new set of files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Shown {
    /// The files whose hunks are hidden.
    pub(crate) collapsed: BTreeSet<PathBuf>,
    /// The long hunks shown in full, by file and position.
    pub(crate) full: BTreeSet<(PathBuf, usize)>,
    /// The hunks open as editable excerpts, by file and position.
    pub(crate) excerpts: BTreeSet<(PathBuf, usize)>,
}

impl Shown {
    /// What to show of `files`: what was shown before of files still there, and those already looked through shut.
    pub(crate) fn carried(&self, before: &[ReviewFile], files: &[ReviewFile]) -> Shown {
        let known: BTreeSet<&Path> = before.iter().map(ReviewFile::path).collect();
        let collapsed = files
            .iter()
            .filter(|f| {
                if known.contains(f.path()) {
                    self.collapsed.contains(f.path())
                } else {
                    f.viewed
                }
            })
            .map(|f| f.path().to_path_buf())
            .collect();
        let full = self
            .full
            .iter()
            .filter(|(path, hunk)| {
                files
                    .iter()
                    .any(|f| f.path() == path && f.diff.hunks.get(*hunk).is_some_and(|h| h.lines.len() > HUNK_CAP))
            })
            .cloned()
            .collect();
        let excerpts = self
            .excerpts
            .iter()
            .filter(|(path, hunk)| files.iter().any(|f| f.path() == path && *hunk < f.diff.hunks.len()))
            .cloned()
            .collect();
        Shown {
            collapsed,
            full,
            excerpts,
        }
    }
}

/// The rows of `files`: each file's header, then, unless it is collapsed, its notice or its hunks, each with its
/// header, its notes and its lines in `columns`; `marks` names the moved ones, as far as they are made.
pub(crate) fn rows(files: &[ReviewFile], shown: &Shown, columns: Columns, marks: &[Inline]) -> Vec<Row> {
    let mut rows = vec![];
    for (f, file) in files.iter().enumerate() {
        rows.push(Row::File(f));
        if shown.collapsed.contains(file.path()) {
            continue;
        }
        if crate::diff_view::notice(Some(&file.diff), false).is_some() {
            rows.push(Row::Notice(f));
            continue;
        }
        for (h, hunk) in file.diff.hunks.iter().enumerate() {
            rows.push(Row::Hunk(f, h));
            let notes = file.hunks.get(h).map_or(0, |r| r.notes.len());
            rows.extend((0..notes).map(|n| Row::Note(f, h, n)));
            if shown.excerpts.contains(&(file.path().to_path_buf(), h)) {
                rows.push(Row::Excerpt(f, h));
                continue;
            }
            let full = shown.full.contains(&(file.path().to_path_buf(), h));
            let lines = if full { hunk.lines.len() } else { capped(hunk) };
            match columns {
                Columns::One => rows.extend((0..lines).map(|l| Row::Line(f, h, l))),
                Columns::Two => {
                    let moved = |l| marks.get(f).is_some_and(|marks| marks.moved(h, l));
                    let pairs = pairs(&hunk.lines[..lines], moved, room);
                    rows.extend(pairs.into_iter().map(|pair| Row::Pair(f, h, pair)));
                }
            }
            if lines < hunk.lines.len() {
                rows.push(Row::More(f, h));
            }
        }
    }
    rows
}

/// How many lines of `hunk` show before the rest waits.
fn capped(hunk: &Hunk) -> usize {
    hunk.lines.len().min(HUNK_CAP)
}

/// How many lines `diff` adds and removes.
pub(crate) fn counts(diff: &FileDiff) -> (usize, usize) {
    let lines = diff.hunks.iter().flat_map(|h| h.lines.iter());
    lines.fold((0, 0), |(added, removed), line| match line.kind {
        LineKind::Added => (added + 1, removed),
        LineKind::Removed => (added, removed + 1),
        LineKind::Context => (added, removed),
    })
}

/// How many checkboxes of hunks `file` has: one for each hunk of its diff, or one for a file without lines to show
/// whose caller named it as a whole.
pub(crate) fn slots(file: &ReviewFile) -> usize {
    if file.diff.hunks.is_empty() {
        file.hunks.len().min(1)
    } else {
        file.diff.hunks.len()
    }
}

/// The number of hunk `h` of file `f`, counted across all files, which a control carries as its tag.
pub(crate) fn ordinal(files: &[ReviewFile], f: usize, h: usize) -> usize {
    files.iter().take(f).map(slots).sum::<usize>() + h
}

/// The file and the hunk of `ordinal`.
pub(crate) fn at_ordinal(files: &[ReviewFile], mut ordinal: usize) -> Option<(usize, usize)> {
    for (f, file) in files.iter().enumerate() {
        let hunks = slots(file);
        if ordinal < hunks {
            return Some((f, ordinal));
        }
        ordinal -= hunks;
    }
    None
}

/// The path as a file's header shows it, both names for a renamed or copied file.
pub(crate) fn shown_path(file: &ReviewFile) -> String {
    let diff = &file.diff;
    match (&diff.change, &diff.old_path, &diff.new_path) {
        (Change::Renamed { .. } | Change::Copied { .. }, Some(old), Some(new)) if old != new => {
            format!("{} → {}", old.display(), new.display())
        }
        _ => file.path().display().to_string(),
    }
}

/// Whether `a` and `b` differ in their flags only, so the rows stay as they are.
pub(crate) fn same_shape(a: &[ReviewFile], b: &[ReviewFile]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            a.diff == b.diff
                && a.hunks.len() == b.hunks.len()
                && a.hunks
                    .iter()
                    .zip(&b.hunks)
                    .all(|(a, b)| a.id == b.id && a.notes == b.notes)
        })
}

/// Where `new` differs from `old`: the first row that differs, how many rows of `old` go from there and how many of
/// `new` come in their place.
pub(crate) fn changed_span(old: &[Row], new: &[Row]) -> (usize, usize, usize) {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    (start, old.len() - start - end, new.len() - start - end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::model::Side;
    use ide_git::Line;

    fn hunk(lines: usize) -> Hunk {
        Hunk {
            old_start: 1,
            old_count: 1,
            new_start: 1,
            new_count: 1,
            section: String::new(),
            lines: (0..lines)
                .map(|i| Line {
                    kind: [LineKind::Context, LineKind::Added, LineKind::Removed][i % 3],
                    old_number: Some(1),
                    new_number: Some(1),
                    content: b"x".to_vec(),
                    missing_newline: false,
                })
                .collect(),
        }
    }

    fn file(path: &str, hunks: Vec<Hunk>, notes: &[usize]) -> ReviewFile {
        let entries = hunks
            .iter()
            .enumerate()
            .map(|(h, _)| ReviewHunk {
                id: format!("{path}#{h}"),
                accepted: true,
                notes: (0..notes.get(h).copied().unwrap_or(0))
                    .map(|n| format!("note {n}"))
                    .collect(),
                locked: false,
            })
            .collect();
        ReviewFile {
            diff: FileDiff {
                old_path: Some(path.into()),
                new_path: Some(path.into()),
                change: Change::Modified,
                old_mode: None,
                new_mode: None,
                binary: false,
                hunks,
            },
            hunks: entries,
            viewed: false,
        }
    }

    #[test]
    fn a_file_brings_its_hunks_with_their_notes_before_their_lines() {
        let files = [
            file("a", vec![hunk(2), hunk(1)], &[1, 0]),
            file("b", vec![hunk(1)], &[]),
        ];
        assert_eq!(
            rows(&files, &Shown::default(), Columns::One, &[]),
            [
                Row::File(0),
                Row::Hunk(0, 0),
                Row::Note(0, 0, 0),
                Row::Line(0, 0, 0),
                Row::Line(0, 0, 1),
                Row::Hunk(0, 1),
                Row::Line(0, 1, 0),
                Row::File(1),
                Row::Hunk(1, 0),
                Row::Line(1, 0, 0),
            ]
        );
    }

    #[test]
    fn a_collapsed_file_shows_its_header_and_a_binary_one_its_notice() {
        let mut binary = file("bin", vec![], &[]);
        binary.diff.binary = true;
        let files = [file("a", vec![hunk(3)], &[2]), binary];
        let shown = Shown {
            collapsed: [PathBuf::from("a")].into(),
            full: BTreeSet::new(),
            excerpts: BTreeSet::new(),
        };
        assert_eq!(
            rows(&files, &shown, Columns::One, &[]),
            [Row::File(0), Row::File(1), Row::Notice(1)]
        );
    }

    #[test]
    fn a_long_hunk_waits_behind_a_button_until_shown_in_full() {
        let files = [file("a", vec![hunk(HUNK_CAP + 5)], &[])];
        let capped = rows(&files, &Shown::default(), Columns::One, &[]);
        assert_eq!(capped.len(), 2 + HUNK_CAP + 1);
        assert_eq!(capped.last(), Some(&Row::More(0, 0)));
        let shown = Shown {
            collapsed: BTreeSet::new(),
            full: [(PathBuf::from("a"), 0)].into(),
            excerpts: BTreeSet::new(),
        };
        let full = rows(&files, &shown, Columns::One, &[]);
        assert_eq!(full.len(), 2 + HUNK_CAP + 5);
        assert_eq!(full.last(), Some(&Row::Line(0, 0, HUNK_CAP + 4)));
    }

    #[test]
    fn two_columns_show_the_same_lines_with_changes_side_by_side() {
        let files = [file("a", vec![hunk(6), hunk(HUNK_CAP + 5)], &[1, 0])];
        let one = rows(&files, &Shown::default(), Columns::One, &[]);
        let two = rows(&files, &Shown::default(), Columns::Two, &[]);
        let lines = |rows: &[Row]| {
            let mut lines: Vec<(usize, usize)> = rows
                .iter()
                .flat_map(|row| match *row {
                    Row::Line(_, h, l) => vec![(h, l)],
                    Row::Pair(_, h, pair) => pair.lines().map(|l| (h, l)).collect(),
                    _ => vec![],
                })
                .collect();
            lines.sort_unstable();
            lines
        };
        assert_eq!(lines(&one), lines(&two));
        assert_eq!(two[..3], one[..3], "the headers and the finding stay");
        assert_eq!(two.last(), Some(&Row::More(0, 1)));
        assert!(two[3..].iter().any(|row| matches!(row, Row::Pair(..))));
        assert!(!two.iter().any(|row| matches!(row, Row::Line(..))));
        let Row::Pair(_, _, context) = two[3] else {
            panic!("a line follows the finding: {:?}", two[3]);
        };
        assert_eq!((context.line(Side::Old), context.line(Side::New)), (Some(0), Some(0)));
        assert!(!two[3].spans() && two[3].first() == one[3] && two[3].shows(one[3]));
        assert!(!two[3].shows(one[4]) && one[4].shows(one[4]));
    }

    #[test]
    fn an_open_excerpt_takes_the_place_of_its_hunks_lines_and_goes_with_its_hunk() {
        let files = [file("a", vec![hunk(2), hunk(1)], &[1, 0])];
        let shown = Shown {
            excerpts: [(PathBuf::from("a"), 0)].into(),
            ..Shown::default()
        };
        assert_eq!(
            rows(&files, &shown, Columns::One, &[]),
            [
                Row::File(0),
                Row::Hunk(0, 0),
                Row::Note(0, 0, 0),
                Row::Excerpt(0, 0),
                Row::Hunk(0, 1),
                Row::Line(0, 1, 0),
            ]
        );
        assert_eq!(shown.carried(&files, &files).excerpts, shown.excerpts);
        let shorter = [file("a", vec![], &[])];
        assert!(shown.carried(&files, &shorter).excerpts.is_empty());
    }

    #[test]
    fn a_file_without_lines_counts_as_one_hunk_when_its_caller_names_it() {
        let mut whole = file("bin", vec![], &[]);
        whole.diff.binary = true;
        whole.hunks = vec![ReviewHunk::new("bin".into(), true, vec![]).with_locked(true)];
        let unnamed = file("mode", vec![], &[]);
        let files = [whole, unnamed, file("a", vec![hunk(1)], &[])];
        assert_eq!((slots(&files[0]), slots(&files[1])), (1, 0));
        assert_eq!(ordinal(&files, 2, 0), 1);
        assert_eq!(at_ordinal(&files, 0), Some((0, 0)));
        assert_eq!(at_ordinal(&files, 1), Some((2, 0)));
        assert!(files[0].hunks()[0].is_locked());
    }

    #[test]
    fn counts_and_ordinals() {
        let files = [file("a", vec![hunk(3), hunk(6)], &[]), file("b", vec![hunk(1)], &[])];
        assert_eq!(counts(&files[0].diff), (3, 3));
        assert_eq!(ordinal(&files, 1, 0), 2);
        assert_eq!(at_ordinal(&files, 2), Some((1, 0)));
        assert_eq!(at_ordinal(&files, 1), Some((0, 1)));
        assert_eq!(at_ordinal(&files, 3), None);
    }

    #[test]
    fn flags_alone_keep_the_shape_and_notes_do_not() {
        let before = [file("a", vec![hunk(2)], &[1])];
        let mut flags = before.clone();
        flags[0].viewed = true;
        flags[0].hunks[0].accepted = false;
        assert!(same_shape(&before, &flags));
        let mut notes = before.clone();
        notes[0].hunks[0].notes.push("more".into());
        assert!(!same_shape(&before, &notes));
        assert!(!same_shape(&before, &[]));
    }

    #[test]
    fn what_was_shown_carries_over_and_new_viewed_files_come_shut() {
        let before = [file("a", vec![hunk(HUNK_CAP + 1)], &[]), file("b", vec![hunk(1)], &[])];
        let shown = Shown {
            collapsed: [PathBuf::from("b")].into(),
            full: [(PathBuf::from("a"), 0)].into(),
            excerpts: BTreeSet::new(),
        };
        let mut c = file("c", vec![hunk(1)], &[]);
        c.viewed = true;
        let mut b = before[1].clone();
        b.viewed = true;
        let after = [before[0].clone(), b, c];
        let carried = shown.carried(&before, &after);
        assert_eq!(carried.collapsed, [PathBuf::from("b"), PathBuf::from("c")].into());
        assert_eq!(carried.full, shown.full);
        assert!(shown.carried(&before, &after[1..]).full.is_empty());
    }

    #[test]
    fn the_changed_span_covers_what_collapsing_a_file_takes_away() {
        let old = [Row::File(0), Row::Hunk(0, 0), Row::Line(0, 0, 0), Row::File(1)];
        let new = [Row::File(0), Row::File(1)];
        assert_eq!(changed_span(&old, &new), (1, 2, 0));
        assert_eq!(changed_span(&new, &old), (1, 0, 2));
        assert_eq!(changed_span(&old, &old), (4, 0, 0));
    }

    #[test]
    fn a_renamed_or_copied_file_shows_both_names_and_others_only_theirs() {
        let mut renamed = file("new.rs", vec![hunk(1)], &[]);
        renamed.diff.old_path = Some("old.rs".into());
        renamed.diff.change = Change::Renamed { similarity: 90 };
        assert_eq!(shown_path(&renamed), "old.rs → new.rs");
        renamed.diff.change = Change::Copied { similarity: 100 };
        assert_eq!(shown_path(&renamed), "old.rs → new.rs");
        renamed.diff.change = Change::Modified;
        assert_eq!(shown_path(&renamed), "new.rs");
        let mut deleted = file("gone.rs", vec![], &[]);
        deleted.diff.new_path = None;
        deleted.diff.change = Change::Deleted;
        assert_eq!(shown_path(&deleted), "gone.rs");
    }
}
