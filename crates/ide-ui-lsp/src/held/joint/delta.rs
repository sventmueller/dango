//! A closed file's part of a workspace edit, kept compact (E324): the changed runs of bytes with the length and
//! checksum of the file before and after, from which either side is rebuilt out of the other exactly, and which tell a
//! change from elsewhere apart from the edit's own.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_core::explain::Explained;
use ide_document::Checksum;
use ide_project::open_files::resolve;
use splat_i18n::tf;

/// How far apart, in lines, a changed run may end in the two texts for the search to find where they agree again.
const LOOK_AHEAD: usize = 64;

/// One side of the change: how long the file is and what it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Side {
    len: usize,
    sum: Checksum,
}

impl Side {
    fn of(bytes: &[u8]) -> Side {
        Side {
            len: bytes.len(),
            sum: Checksum::of(bytes),
        }
    }

    fn holds(&self, bytes: &[u8]) -> bool {
        bytes.len() == self.len && Checksum::of(bytes) == self.sum
    }
}

/// A changed run: where it starts in the bytes before, what it took out and what it put in.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Hunk {
    at: usize,
    removed: Box<[u8]>,
    inserted: Box<[u8]>,
}

/// How a closed file changed, compact and reversible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Delta {
    before: Side,
    after: Side,
    hunks: Vec<Hunk>,
}

impl Delta {
    /// The change from `before` to `after`.
    pub(crate) fn between(before: &[u8], after: &[u8]) -> Delta {
        Delta {
            before: Side::of(before),
            after: Side::of(after),
            hunks: hunks(before, after),
        }
    }

    /// `found` with the change made, if it holds the bytes from before it.
    pub(crate) fn forward(&self, found: &[u8]) -> Option<Vec<u8>> {
        if !self.before.holds(found) {
            return None;
        }
        let mut out = Vec::with_capacity(self.after.len);
        let mut from = 0;
        for hunk in &self.hunks {
            out.extend_from_slice(found.get(from..hunk.at)?);
            out.extend_from_slice(&hunk.inserted);
            from = hunk.at + hunk.removed.len();
        }
        out.extend_from_slice(found.get(from..)?);
        self.after.holds(&out).then_some(out)
    }

    /// `found` with the change taken back, if it holds the bytes the change left.
    pub(crate) fn back(&self, found: &[u8]) -> Option<Vec<u8>> {
        if !self.after.holds(found) {
            return None;
        }
        let mut out = Vec::with_capacity(self.before.len);
        let (mut from, mut shift) = (0usize, 0isize);
        for hunk in &self.hunks {
            let at = hunk.at.checked_add_signed(shift)?;
            out.extend_from_slice(found.get(from..at)?);
            out.extend_from_slice(&hunk.removed);
            from = at + hunk.inserted.len();
            shift += hunk.inserted.len().cast_signed() - hunk.removed.len().cast_signed();
        }
        out.extend_from_slice(found.get(from..)?);
        self.before.holds(&out).then_some(out)
    }

    /// The bytes the record holds.
    pub(crate) fn held(&self) -> usize {
        std::mem::size_of::<Delta>()
            + self
                .hunks
                .iter()
                .map(|hunk| std::mem::size_of::<Hunk>() + hunk.removed.len() + hunk.inserted.len())
                .sum::<usize>()
    }
}

/// The changed runs from `before` to `after`, front to back: lines that agree are skipped, and each run that does not
/// is trimmed to the bytes that differ. Where the texts never agree again within `LOOK_AHEAD` lines the rest is one
/// run, which is larger but as exact.
fn hunks(before: &[u8], after: &[u8]) -> Vec<Hunk> {
    let (old, new) = (lines(before), lines(after));
    let tail = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take_while(|(a, b)| a.1 == b.1)
        .count()
        .min(old.len().min(new.len()));
    let (old, new) = (&old[..old.len() - tail], &new[..new.len() - tail]);
    let (end_old, end_new) = (
        old.last().map_or(0, |line| line.0 + line.1.len()),
        new.last().map_or(0, |line| line.0 + line.1.len()),
    );
    let mut runs = vec![];
    let (mut i, mut j) = (0, 0);
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i].1 == new[j].1 {
            i += 1;
            j += 1;
            continue;
        }
        let (di, dj) = agree_again(&old[i..], &new[j..]).unwrap_or((old.len() - i, new.len() - j));
        let start = (start_of(old, i, end_old), start_of(new, j, end_new));
        let end = (start_of(old, i + di, end_old), start_of(new, j + dj, end_new));
        runs.push(trimmed(start.0, &before[start.0..end.0], &after[start.1..end.1]));
        i += di;
        j += dj;
    }
    runs
}

/// Where line `index` of `lines` starts, or `end` past the last.
fn start_of(lines: &[(usize, &[u8])], index: usize, end: usize) -> usize {
    lines.get(index).map_or(end, |line| line.0)
}

/// How many lines of `old` and `new` to skip to where they agree again, in two lines or at their ends; the fewest.
fn agree_again(old: &[(usize, &[u8])], new: &[(usize, &[u8])]) -> Option<(usize, usize)> {
    let agrees = |a: usize, b: usize| match (old.get(a), new.get(b)) {
        (Some(x), Some(y)) => x.1 == y.1 && old.get(a + 1).map(|l| l.1) == new.get(b + 1).map(|l| l.1),
        _ => false,
    };
    (1..=2 * LOOK_AHEAD).find_map(|distance| {
        (0..=distance)
            .map(|a| (a, distance - a))
            .find(|&(a, b)| a <= LOOK_AHEAD && b <= LOOK_AHEAD && agrees(a, b))
    })
}

/// The run at `at` from `removed` to `inserted`, without the bytes both start and end with.
fn trimmed(at: usize, removed: &[u8], inserted: &[u8]) -> Hunk {
    let head = removed.iter().zip(inserted).take_while(|(a, b)| a == b).count();
    let (removed, inserted) = (&removed[head..], &inserted[head..]);
    let tail = removed
        .iter()
        .rev()
        .zip(inserted.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    Hunk {
        at: at + head,
        removed: removed[..removed.len() - tail].into(),
        inserted: inserted[..inserted.len() - tail].into(),
    }
}

/// The lines of `bytes`, each with its line break and where it starts.
fn lines(bytes: &[u8]) -> Vec<(usize, &[u8])> {
    let mut at = 0;
    bytes
        .split_inclusive(|byte| *byte == b'\n')
        .map(|line| {
            let start = at;
            at += line.len();
            (start, line)
        })
        .collect()
}

/// Writes the closed files of a workspace edit back, or forward again when not `undoing`, if each still holds what
/// the edit, or its undo, left and no editor with unsaved changes shows one of them, `dirty` being the paths those
/// editors show; all of them, or none and why. Reads and writes files, so it belongs on the disk lane.
pub(crate) fn write_back(files: &[(PathBuf, Arc<Delta>)], undoing: bool, dirty: &[PathBuf]) -> Result<(), Explained> {
    let shown = |path: &Path| dirty.iter().any(|shown| shown == path || resolve(shown) == path);
    if let Some((path, _)) = files.iter().find(|(path, _)| shown(path)) {
        let why = tf("„{}“ hat ungesicherte Änderungen.", &[&path.display().to_string()]);
        return Err(Explained(why));
    }
    let paths: Vec<&Path> = files.iter().map(|(path, _)| path.as_path()).collect();
    ide_lsp::workspace_edit::rewrite(&paths, |index, found| {
        let delta = &files[index].1;
        if undoing {
            delta.back(found)
        } else {
            delta.forward(found)
        }
    })
    .map_err(|failure| Explained(failure.message))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small generator of the same numbers on every run.
    struct Numbers(u64);

    impl Numbers {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            usize::try_from(self.0 % n.max(1) as u64).unwrap()
        }
    }

    /// A text of `lines` lines out of few words, so that lines repeat as in code.
    fn text(numbers: &mut Numbers, lines: usize) -> Vec<u8> {
        const WORDS: [&str; 6] = ["let", "x", "= y;", "}", "fn name()", "\r"];
        let mut out = vec![];
        for _ in 0..lines {
            for _ in 0..numbers.below(4) {
                out.extend_from_slice(WORDS[numbers.below(WORDS.len())].as_bytes());
                out.push(b' ');
            }
            out.push(b'\n');
        }
        out
    }

    /// `text` with `edits` replacements as a workspace edit makes them: a range replaced by new bytes.
    fn edited(numbers: &mut Numbers, text: &[u8], edits: usize) -> Vec<u8> {
        let mut out = text.to_vec();
        for _ in 0..edits {
            let start = numbers.below(out.len() + 1);
            let end = (start + numbers.below(12)).min(out.len());
            let new: Vec<u8> = (0..numbers.below(10)).map(|_| b"ab\n\xff_"[numbers.below(5)]).collect();
            out.splice(start..end, new);
        }
        out
    }

    #[test]
    fn undo_and_redo_from_the_compact_record_give_the_same_bytes_as_the_full_texts() {
        let mut numbers = Numbers(0x9e37_79b9_7f4a_7c15);
        for round in 0..400 {
            let lines = numbers.below(300);
            let before = text(&mut numbers, lines);
            let edits = 1 + numbers.below(8);
            let after = edited(&mut numbers, &before, edits);
            let delta = Delta::between(&before, &after);
            assert_eq!(delta.forward(&before).as_deref(), Some(&*after), "round {round}");
            assert_eq!(delta.back(&after).as_deref(), Some(&*before), "round {round}");
            let mut redone = after.clone();
            for _ in 0..3 {
                let undone = delta.back(&redone).unwrap();
                redone = delta.forward(&undone).unwrap();
            }
            assert_eq!(redone, after, "round {round}");
        }
    }

    #[test]
    fn a_change_from_elsewhere_is_told_apart_as_the_full_texts_did() {
        let before = b"fn old() {}\nold();\nlet a = old;\n".to_vec();
        let after = b"fn new() {}\nnew();\nlet a = new;\n".to_vec();
        let delta = Delta::between(&before, &after);
        let mut touched = after.clone();
        touched[14] = b'N';
        assert_eq!(delta.back(&touched), None, "same length, other bytes");
        assert_eq!(delta.back(&after[1..]), None, "shorter");
        assert_eq!(delta.forward(&after), None, "the edit is already there");
        assert_eq!(delta.back(&before), None, "it is already undone");
        assert_eq!(delta.forward(&before).as_deref(), Some(&*after));
    }

    #[test]
    fn identical_texts_and_texts_without_line_breaks_round_trip() {
        for (before, after) in [
            (&b""[..], &b""[..]),
            (b"same\n", b"same\n"),
            (b"", b"new"),
            (b"old", b""),
            (b"one line", b"one other line"),
            (b"a\nb\nc", b"a\nB\nc\nd"),
        ] {
            let delta = Delta::between(before, after);
            assert_eq!(delta.forward(before).as_deref(), Some(after));
            assert_eq!(delta.back(after).as_deref(), Some(before));
        }
    }

    #[test]
    fn a_rename_in_a_large_file_is_held_in_a_few_hundred_bytes() {
        let mut before = vec![];
        for n in 0..20_000 {
            before.extend_from_slice(format!("let value_{n} = old_name(value_{n});\n").as_bytes());
        }
        let after = String::from_utf8(before.clone())
            .unwrap()
            .replacen("old_name(value_17)", "new_name(value_17)", 1)
            .replacen("old_name(value_19000)", "new_name(value_19000)", 1)
            .into_bytes();
        let delta = Delta::between(&before, &after);
        let full = before.len() + after.len();
        assert!(delta.held() < 512, "{} bytes held for a {full}-byte pair", delta.held());
        assert_eq!(delta.hunks.len(), 2);
        assert_eq!(delta.back(&after).as_deref(), Some(&*before));
    }

    #[test]
    fn writing_back_needs_every_file_as_the_edit_left_it_and_none_shown_with_changes() {
        let dir = std::env::temp_dir().join(format!("ide-lsp-joint-write-back-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.canonicalize().unwrap();
        let (a, b) = (root.join("a.rs"), root.join("b.rs"));
        std::fs::write(&a, "new a\n").unwrap();
        std::fs::write(&b, "new b\n").unwrap();
        let files = vec![
            (a.clone(), Arc::new(Delta::between(b"old a\n", b"new a\n"))),
            (b.clone(), Arc::new(Delta::between(b"old b\n", b"new b\n"))),
        ];
        assert!(
            write_back(&files, true, std::slice::from_ref(&b)).is_err_and(|why| why.0.contains("ungesicherte")),
            "b is shown with changes"
        );
        std::fs::write(&b, "typed b\n").unwrap();
        let changed = write_back(&files, true, &[]).unwrap_err();
        assert!(changed.0.contains("b.rs") && !changed.0.contains("a.rs"), "{changed}");
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "new a\n", "a stays as it was too");
        std::fs::write(&b, "new b\n").unwrap();
        write_back(&files, true, &[]).unwrap();
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "old a\n");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "old b\n");
        assert!(write_back(&files, true, &[]).is_err(), "undone already");
        write_back(&files, false, &[]).unwrap();
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "new b\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
