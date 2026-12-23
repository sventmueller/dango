//! What the change marks compare with and how: the file in the last commit and, in a folder the user trusts, in the
//! index (E365), and the comparison by lines from the document's rope, again only around the lines edited since the
//! last one where it can (E367).

use std::path::Path;

use ide_document::line_diff::{self, LineHunk, Touched};
use ide_document::{Change, Revision, Snapshot, Text};

/// The file in the last commit, as the marks compare against it.
#[derive(Clone)]
pub(super) struct Head {
    pub(super) commit: String,
    pub(super) text: Text,
    /// The bytes `text` holds beside the document: none where it is the text the file held, as it mostly is.
    pub(super) apart: usize,
    /// Whether `text` is byte for byte what git holds, so that a patch from it applies: UTF-8 without a byte order mark.
    pub(super) exact: bool,
}

impl Head {
    /// `decoded` committed as `commit`, sharing `saved`, the text the file held when the document read it, where the
    /// file did not change since the commit (E327).
    pub(super) fn new(commit: String, decoded: &str, saved: Option<&Text>) -> Head {
        let (text, apart) = shared(decoded, saved);
        Head {
            commit,
            text,
            apart,
            exact: true,
        }
    }

    /// The commit `commit` holding `bytes`, or `None` where they are no text.
    fn read(commit: String, bytes: Vec<u8>, saved: Option<&Text>) -> Option<Head> {
        let exact = exact(&bytes);
        let mut head = Head::new(commit, &decode(bytes)?, saved);
        head.exact = exact;
        Some(head)
    }
}

/// The file as staged, which the marks of a folder the user trusts compare the text with (E365).
#[derive(Clone)]
pub(super) struct Index {
    pub(super) text: Text,
    pub(super) apart: usize,
    /// Where the index differs from the last commit, in lines of the index.
    pub(super) staged: Vec<LineHunk>,
    pub(super) lines: usize,
    /// Whether `text` is byte for byte what the index holds, as [`Head::exact`] says it of the commit.
    pub(super) exact: bool,
}

impl Index {
    pub(super) fn new(decoded: &str, saved: Option<&Text>, head: &Head) -> Index {
        let (text, apart) = shared(decoded, saved);
        let staged = line_diff::line_hunks(&head.text, &text);
        let lines = line_diff::line_total(&text);
        Index {
            text,
            apart,
            staged,
            lines,
            exact: true,
        }
    }

    fn read(bytes: Vec<u8>, saved: Option<&Text>, head: &Head) -> Option<Index> {
        let exact = exact(&bytes);
        let mut index = Index::new(&decode(bytes)?, saved, head);
        index.exact = exact;
        Some(index)
    }
}

/// `decoded` as a text, the very text of `saved` where they are the same, and the bytes it holds beside it.
fn shared(decoded: &str, saved: Option<&Text>) -> (Text, usize) {
    match saved {
        Some(saved) if *saved.rope() == decoded => (saved.clone(), 0),
        _ => (Text::new(decoded), decoded.len()),
    }
}

/// The text in the commit or the index, as the document would read it, or `None` for a file that is not UTF-8 or
/// UTF-16 text.
pub(super) fn decode(bytes: Vec<u8>) -> Option<String> {
    let (_, decoded) = ide_document::Encoding::read(bytes)?;
    Some(ide_document::FileFormat::of(&decoded).1.to_string())
}

/// Whether [`decode`] gives back `bytes` unchanged: UTF-8 without a byte order mark.
fn exact(bytes: &[u8]) -> bool {
    !bytes.starts_with(b"\xEF\xBB\xBF") && std::str::from_utf8(bytes).is_ok()
}

/// Where the last commit and the index are read: without git in a folder the user does not trust (E22).
#[derive(Clone)]
pub(super) struct Source {
    pub(super) place: ide_git::Where,
    pub(super) trusted: bool,
}

/// The file's last commit and, where git may run and the index holds the file, its staged version; `None` outside a
/// repository, before the first commit, for a file the commit does not hold, and for a repository this reader cannot
/// read. When git fails the marks stay against `known`, as without any the file would look unchanged.
pub(super) fn read(
    path: &Path,
    known: Option<Head>,
    source: &Source,
    saved: Option<&Text>,
) -> Option<(Head, Option<Index>)> {
    let git = match &source.place {
        ide_git::Where::Here if !source.trusted => return read_head_here(path, known, saved).map(|head| (head, None)),
        ide_git::Where::Waits => return None,
        place => ide_ui_git::git()?.at(place)?,
    };
    if !source.trusted {
        let (commit, bytes) = match git.head_file(path, ide_git::Policy::Trusted) {
            Ok(found) => found?,
            Err(error) => return still(known, &error),
        };
        return Some((reuse(known, commit.to_string(), bytes, saved)?, None));
    }
    let found = match git.head_and_index_file(path, ide_git::Policy::Trusted) {
        Ok(found) => found?,
        Err(error) => return still(known, &error),
    };
    let head = reuse(known, found.commit.to_string(), found.head, saved)?;
    let index = found.index.and_then(|bytes| Index::read(bytes, saved, &head));
    Some((head, index))
}

/// `known` as the version to compare with while git fails with `error`.
fn still(known: Option<Head>, error: &ide_git::Error) -> Option<(Head, Option<Index>)> {
    ide_core::diag::report("reading what a file is compared with", error);
    known.map(|head| (head, None))
}

/// The commit `commit` holding `bytes`, as `known` already has it where it is that commit.
fn reuse(known: Option<Head>, commit: String, bytes: Vec<u8>, saved: Option<&Text>) -> Option<Head> {
    if let Some(known) = known.filter(|known| known.commit == commit) {
        return Some(known);
    }
    Head::read(commit, bytes, saved)
}

fn read_head_here(path: &Path, known: Option<Head>, saved: Option<&Text>) -> Option<Head> {
    let repository = splat_git::find(path)?;
    let commit = repository.head_commit().ok()??.to_string();
    if let Some(known) = known.filter(|known| known.commit == commit) {
        return Some(known);
    }
    let bytes = repository.head_version(path).ok()??;
    Head::read(commit, bytes, saved)
}

/// The edits of a document since a comparison, one revision after the other; `lost` once one was missed, after which
/// only a whole comparison holds.
#[derive(Clone)]
pub(super) struct Since {
    pub(super) touched: Touched,
    pub(super) at: Revision,
    pub(super) lost: bool,
}

impl Since {
    pub(super) fn new(revision: Revision) -> Since {
        Since {
            touched: Touched::default(),
            at: revision,
            lost: false,
        }
    }

    pub(super) fn note(&mut self, change: &Change) {
        if self.lost {
            return;
        }
        if change.revision.get() == self.at.get() + 1 {
            self.touched.note(change);
            self.at = change.revision;
        } else {
            self.lost = true;
        }
    }

    /// The edits that lead from the comparison to `revision`, if all are known.
    pub(super) fn reaching(&self, revision: Revision) -> Option<&Touched> {
        (!self.lost && self.at == revision).then_some(&self.touched)
    }
}

/// What a comparison found: the hunks of `base` against the text, its lines, and the revision it is of.
pub(super) struct Found {
    pub(super) hunks: Vec<LineHunk>,
    pub(super) lines: usize,
    pub(super) revision: Revision,
}

/// Compares the text of `snapshot` with `base`, from `previous` and the edits since where those are given.
pub(super) fn compare(base: &Text, snapshot: &Snapshot, previous: Option<(&[LineHunk], &Touched)>) -> Found {
    let text = snapshot.text();
    let hunks = match previous {
        Some((hunks, touched)) => line_diff::rediff(base, text, hunks, touched),
        None => line_diff::line_hunks(base, text),
    };
    Found {
        hunks,
        lines: line_diff::line_total(text),
        revision: snapshot.revision(),
    }
}

/// Where line `line` of the text, counted from 0, stands in the text the hunks compare with; `None` for a line that
/// a hunk added or changed.
pub(super) fn to_base(hunks: &[LineHunk], line: usize) -> Option<usize> {
    let before = hunks.partition_point(|h| h.new.start <= line);
    if hunks[..before].last().is_some_and(|h| h.new.contains(&line)) {
        return None;
    }
    let shift: isize = hunks[..before]
        .iter()
        .map(|h| signed(h.old.len()) - signed(h.new.len()))
        .sum();
    usize::try_from(signed(line) + shift).ok()
}

fn signed(value: usize) -> isize {
    isize::try_from(value).unwrap_or(isize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_committed_text_shares_the_saved_text_where_the_file_did_not_change() {
        let saved = Text::new("fn main() {}\n");
        let same = Head::new("c1".into(), "fn main() {}\n", Some(&saved));
        assert_eq!(same.apart, 0, "one copy, counted once");
        assert_eq!(same.text.to_string(), "fn main() {}\n");
        let changed = Head::new("c1".into(), "fn old() {}\n", Some(&saved));
        assert_eq!(
            changed.apart,
            "fn old() {}\n".len(),
            "a committed text of its own counts apart"
        );
        assert_eq!(changed.text.to_string(), "fn old() {}\n");
        let unsaved = Head::new("c1".into(), "x\n", None);
        assert_eq!(unsaved.apart, 2);
    }

    #[test]
    fn the_index_knows_where_it_differs_from_the_commit() {
        let head = Head::new("c1".into(), "a\nb\nc\n", None);
        let index = Index::new("a\nB\nc\nd\n", None, &head);
        assert_eq!(index.lines, 4);
        assert_eq!(
            index.staged,
            [LineHunk { old: 1..2, new: 1..2 }, LineHunk { old: 3..3, new: 3..4 }]
        );
    }

    #[test]
    fn a_line_maps_to_the_base_unless_a_hunk_added_or_changed_it() {
        let hunks = line_diff::line_hunks(&Text::new("a\nb\nc\nd\n"), &Text::new("a\nB\nc\nnew\nd\n"));
        let mapped: Vec<_> = (0..5).map(|line| to_base(&hunks, line)).collect();
        assert_eq!(mapped, [Some(0), None, Some(2), None, Some(3)]);
        let removed = line_diff::line_hunks(&Text::new("a\nb\nc\n"), &Text::new("a\nc\n"));
        assert_eq!(to_base(&removed, 1), Some(2), "lines after a removal move up");
    }

    #[test]
    fn committed_text_loses_its_byte_order_mark() {
        assert_eq!(decode(b"\xEF\xBB\xBFtext".to_vec()).as_deref(), Some("text"));
        assert_eq!(decode(vec![0xFF, 0xFE, b'a', 0]).as_deref(), Some("a"));
        assert_eq!(decode(vec![0xC3, 0x28]), None);
    }

    #[test]
    fn only_utf8_without_a_byte_order_mark_is_read_exactly() {
        let head = Head::read("c1".into(), b"a\r\nb\n".to_vec(), None).unwrap();
        assert!(head.exact);
        assert!(
            !Head::read("c1".into(), b"\xEF\xBB\xBFa\n".to_vec(), None)
                .unwrap()
                .exact
        );
        let wide = Index::read(vec![0xFF, 0xFE, b'a', 0, b'\n', 0], None, &head).unwrap();
        assert!(!wide.exact);
        assert_eq!(wide.text.to_string(), "a\n");
    }
}
