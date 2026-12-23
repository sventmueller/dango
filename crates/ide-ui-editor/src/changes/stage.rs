//! What the popover's buttons do with a hunk: put its replaced lines back as one undoable step, or stage or unstage it
//! with `git apply` (E365), each only while the hunk is still what the popover showed.

use std::path::{Path, PathBuf};

use dispatch2::MainThreadBound;
use ide_document::Text;
use ide_document::line_diff::LineHunk;
use ide_git::{FileDiff, Policy};
use ide_ui_common::alert::Alert;
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use splat_i18n::t;

use super::compare::{Head, Index, decode};
use super::popover::{Shown, dismiss, with_breaks};
use crate::util::main_soon;
use crate::view::EditorTextView;

/// A hunk as `git apply --cached` takes it, with the commit and the index it was found against.
#[derive(Clone)]
pub(super) struct Patch {
    /// The hunk without context and without the file's path, which the repository gives.
    diff: FileDiff,
    commit: String,
    index: Text,
}

impl Patch {
    /// The hunk `hunk` from the lines of `old` to those of `new`; `None` where a text has a lone CR, which git does not
    /// take as a line break, so that its lines are numbered otherwise, and where the commit or the index is not text
    /// byte for byte as git holds it.
    pub(super) fn of(old: &Text, new: &Text, hunk: &LineHunk, head: &Head, index: &Index) -> Option<Patch> {
        if lone_cr(old) || lone_cr(new) || !head.exact || !index.exact {
            return None;
        }
        let removed = lines(old, &hunk.old, ide_git::LineKind::Removed)?;
        let added = lines(new, &hunk.new, ide_git::LineKind::Added)?;
        let number = |range: &std::ops::Range<usize>| {
            let start = if range.is_empty() { range.start } else { range.start + 1 };
            Some((u32::try_from(start).ok()?, u32::try_from(range.len()).ok()?))
        };
        let ((old_start, old_count), (new_start, new_count)) = (number(&hunk.old)?, number(&hunk.new)?);
        let hunk = ide_git::Hunk {
            old_start,
            old_count,
            new_start,
            new_count,
            section: String::new(),
            lines: removed.into_iter().chain(added).collect(),
        };
        let diff = FileDiff {
            old_path: None,
            new_path: None,
            change: ide_git::Change::Modified,
            old_mode: None,
            new_mode: None,
            binary: false,
            hunks: vec![hunk],
        };
        Some(Patch {
            diff,
            commit: head.commit.clone(),
            index: index.text.clone(),
        })
    }
}

/// The hunk `hunk` from the index to the editor's `text`, as [`Patch::of`]; `None` where a line it adds ends
/// otherwise than the index's lines do, as the comparison takes CRLF and LF for the same and `git apply` would not.
pub(super) fn staging(text: &Text, hunk: &LineHunk, head: &Head, index: &Index) -> Option<Patch> {
    let crlf = index_crlf(&index.text)?;
    for number in hunk.new.clone() {
        let line = text.line(number)?;
        if line
            .strip_suffix('\n')
            .is_some_and(|content| content.ends_with('\r') != crlf)
        {
            return None;
        }
    }
    Patch::of(&index.text, text, hunk, head, index)
}

/// Whether every line of `text` ends in CRLF, `Some(false)` where none does or it has no line break, `None` where they
/// are mixed.
fn index_crlf(text: &Text) -> Option<bool> {
    let (mut breaks, mut crlf, mut before) = (0usize, 0usize, 0u8);
    for byte in text.rope().bytes() {
        if byte == b'\n' {
            breaks += 1;
            crlf += usize::from(before == b'\r');
        }
        before = byte;
    }
    match crlf {
        0 => Some(false),
        all if all == breaks => Some(true),
        _ => None,
    }
}

fn lone_cr(text: &Text) -> bool {
    let mut bytes = text.rope().bytes().peekable();
    while let Some(byte) = bytes.next() {
        if byte == b'\r' && bytes.peek() != Some(&b'\n') {
            return true;
        }
    }
    false
}

/// The lines `range` of `text` as lines of a patch of `kind`, a CR before the LF kept as git keeps it.
fn lines(text: &Text, range: &std::ops::Range<usize>, kind: ide_git::LineKind) -> Option<Vec<ide_git::Line>> {
    range
        .clone()
        .map(|number| {
            let line = text.line(number)?;
            let content = line.strip_suffix('\n');
            let numbered = u32::try_from(number + 1).ok();
            Some(ide_git::Line {
                kind,
                old_number: numbered.filter(|_| kind == ide_git::LineKind::Removed),
                new_number: numbered.filter(|_| kind == ide_git::LineKind::Added),
                content: content.unwrap_or(&*line).as_bytes().to_vec(),
                missing_newline: content.is_none(),
            })
        })
        .collect()
}

/// Puts the replaced lines of the hunk the popover shows back, as one undoable step, if its lines are as they were.
pub(crate) fn revert(view: &EditorTextView) {
    let shown = view.ivars().marks.borrow_mut().shown.take();
    dismiss(view);
    let Some(Shown {
        base_lines,
        range: Some((start, end)),
        ..
    }) = shown
    else {
        return;
    };
    let edit = {
        let document = view.document();
        let Some(range) = document.resolve_range(&start, &end).untouched() else {
            drop(document);
            super::compare(view);
            return;
        };
        let ending = document.line_endings().dominant.as_str();
        (range, with_breaks(&base_lines, ending))
    };
    crate::lsp::apply_text_edits(view, vec![edit]);
    super::compare(view);
}

/// Stages the hunk the popover shows, from the text as it is, saved or not.
pub(crate) fn stage(view: &EditorTextView) {
    run(view, true);
}

/// Takes the staged hunk the popover shows out of the index again.
pub(crate) fn unstage(view: &EditorTextView) {
    run(view, false);
}

/// Why a hunk was not staged or unstaged.
enum Failure {
    /// The text, the commit or the index changed since the popover showed the hunk.
    Moved,
    Git(ide_git::Error),
}

fn run(view: &EditorTextView, staging: bool) {
    let shown = view.ivars().marks.borrow_mut().shown.take();
    dismiss(view);
    let Some(Shown {
        patch: Some(patch),
        range,
        ..
    }) = shown
    else {
        return;
    };
    let untouched = range.is_none_or(|(start, end)| view.document().resolve_range(&start, &end).untouched().is_some());
    let Some(path) = view.document().path().map(Path::to_path_buf).filter(|_| untouched) else {
        super::compare(view);
        return;
    };
    let place = ide_ui_git::place(&path);
    let editor = MainThreadBound::new(Weak::from(view), view.mtm());
    let queued = ide_core::lane::WORK.ask(
        move || apply(&path, &place, patch, staging),
        move |answer| {
            main_soon(move || {
                if let Some(view) = MainThreadMarker::new().and_then(|mtm| editor.get(mtm).load()) {
                    done(&view, staging, answer);
                }
            })
        },
    );
    if queued.is_err() {
        super::compare(view);
    }
}

fn apply(path: &Path, place: &ide_git::Where, patch: Patch, staging: bool) -> Result<(), Failure> {
    let git = ide_ui_git::git()
        .and_then(|git| git.at(place))
        .ok_or(Failure::Git(ide_git::Error::GitMissing))?;
    let now = git
        .head_and_index_file(path, Policy::Trusted)
        .map_err(Failure::Git)?
        .ok_or(Failure::Moved)?;
    let index = now.index.and_then(decode);
    if now.commit.as_str() != patch.commit || index.is_none_or(|index| *patch.index.rope() != index.as_str()) {
        return Err(Failure::Moved);
    }
    let repository = git.discover(path, Policy::Trusted).map_err(Failure::Git)?;
    let relative = relative(repository.root(), path).ok_or(Failure::Moved)?;
    let mut diff = patch.diff;
    diff.old_path = Some(relative.clone());
    diff.new_path = Some(relative);
    let applied = if staging {
        repository.stage_hunks(&diff, &[0])
    } else {
        repository.unstage_hunks(&diff, &[0])
    };
    applied.map_err(Failure::Git)
}

/// `path` inside the working tree at `root`, also where one of them is reached through a symbolic link.
fn relative(root: &Path, path: &Path) -> Option<PathBuf> {
    ide_core::main_guard::blocking("staging a hunk");
    if let Ok(inside) = path.strip_prefix(root) {
        return Some(inside.to_path_buf());
    }
    let root = root.canonicalize().ok()?;
    let parent = path.parent()?.canonicalize().ok()?;
    Some(parent.strip_prefix(root).ok()?.join(path.file_name()?))
}

fn done(view: &EditorTextView, staging: bool, answer: Option<Result<(), Failure>>) {
    super::reload(view, true);
    if let Some(workspace) = view.workspace() {
        ide_ui_git::refresh(&workspace);
    }
    let detail = match answer {
        Some(Ok(())) => return,
        Some(Err(Failure::Moved)) => {
            t("Der Abschnitt, der letzte Commit oder die vorgemerkten Änderungen haben sich inzwischen geändert.")
                .to_string()
        }
        Some(Err(Failure::Git(error))) => error.to_string(),
        None => t("Git ist unerwartet abgebrochen.").to_string(),
    };
    let Some(window) = view.window() else { return };
    let message = if staging {
        t("Der Abschnitt ließ sich nicht vormerken.")
    } else {
        t("Die Vormerkung des Abschnitts ließ sich nicht zurücknehmen.")
    };
    Alert::new(view.mtm(), message)
        .warning()
        .informative(&detail)
        .sheet(&window, |_| {});
}

#[cfg(test)]
mod tests {
    use ide_document::line_diff::line_hunks;

    use super::*;

    fn patch(old: &str, new: &str) -> Option<FileDiff> {
        let (old, new) = (Text::new(old), Text::new(new));
        let head = Head::new("c1".into(), "", None);
        let index = Index::new("", None, &head);
        let hunk = line_hunks(&old, &new).into_iter().next()?;
        Patch::of(&old, &new, &hunk, &head, &index).map(|patch| patch.diff)
    }

    #[test]
    fn a_hunk_becomes_a_patch_without_context() {
        let diff = patch("a\nb\nc\n", "a\nB\nc\n").unwrap();
        let hunk = &diff.hunks[0];
        assert_eq!(
            (hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count),
            (2, 1, 2, 1)
        );
        let lines: Vec<_> = hunk.lines.iter().map(|l| (l.kind, l.text().to_string())).collect();
        assert_eq!(
            lines,
            [
                (ide_git::LineKind::Removed, "b".to_string()),
                (ide_git::LineKind::Added, "B".to_string())
            ]
        );
        let added = patch("a\nc\n", "a\nb\nc\n").unwrap();
        assert_eq!(
            (
                added.hunks[0].old_start,
                added.hunks[0].old_count,
                added.hunks[0].new_start
            ),
            (1, 0, 2),
            "an added line comes after the line before it"
        );
    }

    #[test]
    fn crlf_stays_in_the_lines_and_a_missing_last_break_is_marked() {
        let diff = patch("a\r\nb", "a\r\nc").unwrap();
        let lines = &diff.hunks[0].lines;
        assert!(lines.iter().all(|l| l.missing_newline));
        let crlf = patch("a\r\n", "b\r\n").unwrap();
        assert_eq!(crlf.hunks[0].lines[0].content, b"a\r");
        assert!(patch("a\rb\n", "a\rc\n").is_none(), "a lone CR is no break to git");
        assert!(patch("a\nb\r", "a\nc\r").is_none());
    }

    fn staged(index: &str, text: &str) -> Option<FileDiff> {
        let head = Head::new("c1".into(), index, None);
        let index = Index::new(index, None, &head);
        let text = Text::new(text);
        let hunk = line_hunks(&index.text, &text).into_iter().next()?;
        staging(&text, &hunk, &head, &index).map(|patch| patch.diff)
    }

    #[test]
    fn a_line_is_staged_only_with_the_line_break_of_the_index() {
        assert!(staged("a\nb\n", "a\nB\n").is_some());
        assert!(staged("a\r\nb\r\n", "a\r\nB\r\n").is_some());
        assert!(staged("a\r\nb\r\n", "a\r\nB\n").is_none(), "LF into a CRLF index");
        assert!(staged("a\nb\n", "a\nB\r\n").is_none(), "CRLF into an LF index");
        assert!(staged("a\r\nb\n", "a\r\nB\n").is_none(), "an index of mixed breaks");
    }

    #[test]
    fn nothing_is_staged_into_an_index_that_is_not_utf8_as_read() {
        let head = Head::new("c1".into(), "a\n", None);
        let mut index = Index::new("a\n", None, &head);
        index.exact = false;
        let text = Text::new("a\nb\n");
        let hunk = line_hunks(&index.text, &text).into_iter().next().unwrap();
        assert!(staging(&text, &hunk, &head, &index).is_none());
        assert!(Patch::of(&head.text, &index.text, &hunk, &head, &index).is_none());
    }

    #[test]
    fn a_path_is_found_inside_its_working_tree() {
        assert_eq!(
            relative(Path::new("/repo"), Path::new("/repo/src/lib.rs")),
            Some(PathBuf::from("src/lib.rs"))
        );
    }
}
