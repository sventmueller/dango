//! Change marks in the line number column: where the text differs from its file in the last commit (E11), read with
//! splat-git, which starts no process and so works in folders the user does not trust (E22); in a remote workspace's
//! copy with `git cat-file` on its server once the user let it run there, and never from a repository of this Mac
//! above the copy (E212). In a folder the user trusts the marks compare with the index instead and show what is
//! staged in a second tone (E365). A click on a mark shows the lines it replaced in a popover that can put them back,
//! stage or unstage them.
//!
//! The comparison reads both texts by lines from their ropes and, after typing, compares again only around the edited
//! lines (E367); until it has, the marks of the edited lines are shown as stale.

use std::ops::Range;
use std::path::Path;
use std::time::Duration;

use dispatch2::MainThreadBound;
use ide_document::line_diff::LineHunk;
use ide_document::{Change, Revision};
use ide_ui_common::workspace_host::Trust;
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSColor, NSPopover};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::t;

use super::view::EditorTextView;
use crate::followers::{Follower, Turn};
use crate::util::main_soon;
use compare::{Head, Index, Since, Source};

mod compare;
mod popover;
#[cfg(feature = "selftest")]
mod selftest_probe;
mod stage;
pub(crate) use popover::{clicked, dismiss};
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
pub(crate) use stage::{revert, stage, unstage};

/// How long typing pauses before the marks follow it.
const DELAY: f64 = 0.3;
/// How long the repository settles after a change in `.git` before its commit is read again.
const HEAD_DELAY: f64 = 0.4;

/// What an editor knows about its file's last commit, its index and where its text differs.
#[derive(Default)]
pub(crate) struct Marks {
    head: Option<Head>,
    /// The file as staged, where the marks compare with it rather than with the commit.
    index: Option<Index>,
    /// Where the text differs from the index, or from the commit without one.
    hunks: Vec<LineHunk>,
    /// The lines of the text the hunks were found in, to place a removal behind the last line.
    lines: usize,
    /// The document's revision the hunks were found in.
    revision: Option<Revision>,
    /// The edits since `revision`, whose lines are stale until the next comparison.
    since: Option<Since>,
    /// The edits since the text the running comparison looks at.
    following: Option<Since>,
    /// Counts questions, so that the answer to an older one is dropped.
    asked: u64,
    running: Option<Request>,
    pending: Option<Request>,
    popover: Option<Retained<NSPopover>>,
    /// The hunk the popover shows.
    shown: Option<popover::Shown>,
}

impl Marks {
    /// The running comparison ends unseen, as its editor has no window; it runs again with the next one asked for.
    fn set_aside(&mut self) {
        if let Some(running) = self.running.take() {
            self.pending = Some(self.pending.map_or(running, |pending| pending.max(running)));
        }
        self.following = None;
    }

    /// The text the hunks compare with.
    fn base(&self) -> Option<&ide_document::Text> {
        match (&self.index, &self.head) {
            (Some(index), _) => Some(&index.text),
            (None, Some(head)) => Some(&head.text),
            (None, None) => None,
        }
    }
}

/// How a line is marked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub enum Mark {
    Added,
    Modified,
    /// Lines were removed in front of this one.
    RemovedAbove,
    /// Lines were removed behind this one, the last.
    RemovedBelow,
}

impl Mark {
    pub(crate) fn color(self) -> Retained<NSColor> {
        match self {
            Mark::Added => NSColor::systemGreenColor(),
            Mark::Modified => NSColor::systemBlueColor(),
            Mark::RemovedAbove | Mark::RemovedBelow => NSColor::systemRedColor(),
        }
    }

    fn description(self) -> &'static str {
        match self {
            Mark::Added => t("Seit dem letzten Commit hinzugefügt"),
            Mark::Modified => t("Seit dem letzten Commit geändert"),
            Mark::RemovedAbove | Mark::RemovedBelow => t("Seit dem letzten Commit gelöscht"),
        }
    }
}

/// Against what a mark compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// The last commit, in a folder the user does not trust.
    Head,
    /// The index: a change not staged yet.
    Unstaged,
    /// The last commit against the index: a staged change.
    Staged,
}

/// How a line is marked and in which tone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Marked {
    pub(crate) mark: Mark,
    pub(crate) stage: Stage,
    /// An edit since the last comparison touched it.
    pub(crate) stale: bool,
}

impl Marked {
    pub(crate) fn description(self) -> &'static str {
        let removed = matches!(self.mark, Mark::RemovedAbove | Mark::RemovedBelow);
        match (self.stage, self.mark) {
            (Stage::Head, mark) => mark.description(),
            (Stage::Unstaged, Mark::Added) => t("Hinzugefügt, nicht vorgemerkt"),
            (Stage::Unstaged, _) if removed => t("Gelöscht, nicht vorgemerkt"),
            (Stage::Unstaged, _) => t("Geändert, nicht vorgemerkt"),
            (Stage::Staged, Mark::Added) => t("Hinzugefügt und vorgemerkt"),
            (Stage::Staged, _) if removed => t("Gelöscht und vorgemerkt"),
            (Stage::Staged, _) => t("Geändert und vorgemerkt"),
        }
    }
}

/// How `hunk` marks the lines it has.
fn kind(hunk: &LineHunk) -> Mark {
    if hunk.old.is_empty() {
        Mark::Added
    } else if hunk.new.is_empty() {
        Mark::RemovedAbove
    } else {
        Mark::Modified
    }
}

/// Reads the file's last commit again and compares; `force` reads it even when the commit is the one already known.
pub(crate) fn reload(view: &EditorTextView, force: bool) {
    // A large file's comparison would hold its last commit's text and the diff of both (E235).
    if view.document().path().is_some() && !view.document().is_large() {
        request(view, if force { Request::Force } else { Request::Reload });
    } else {
        clear(view);
    }
}

/// The marks of the lines an edit touched are stale at once.
pub(crate) const STALE: Follower = Follower::each(
    ide_core::signpost::name!("edit: stale change marks"),
    Turn::Track,
    edited,
);

/// The text is compared with its last commit once typing rests.
pub(crate) const MARKS: Follower = Follower::once(
    ide_core::signpost::name!("edit: change marks"),
    Turn::Schedule,
    |view, _| schedule(view),
)
.restarting(schedule);

/// Compares the text with the commit once typing pauses.
pub(crate) fn schedule(view: &EditorTextView) {
    if view.ivars().marks.borrow().head.is_some() {
        view.later(sel!(ideGitMarks), DELAY);
    }
}

/// `change` was made in the text: the marks of the lines it touched are stale from now on.
pub(crate) fn edited(view: &EditorTextView, change: &Change) {
    let mut marks = view.ivars().marks.borrow_mut();
    if let Some(since) = &mut marks.since {
        since.note(change);
    }
    if let Some(following) = &mut marks.following {
        following.note(change);
    }
}

/// Something in a `.git` folder changed: the commit or the index may have moved.
pub(crate) fn schedule_head(view: &EditorTextView) {
    view.later(sel!(ideGitHead), HEAD_DELAY);
}

/// Compares the text as it is now with the commit known.
pub(crate) fn compare(view: &EditorTextView) {
    request(view, Request::Compare);
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Request {
    Compare,
    Reload,
    Force,
}

fn request(view: &EditorTextView, request: Request) {
    let mut marks = view.ivars().marks.borrow_mut();
    marks.asked += 1;
    // An outstanding HEAD read can carry information a plain comparison still needs.
    marks.pending = Some(
        request
            .max(marks.running.unwrap_or(request))
            .max(marks.pending.unwrap_or(request)),
    );
    drop(marks);
    start(view);
}

/// Where the marks of `view` read the commit and the index: with git only inside a folder the user trusts (E22).
fn source(view: &EditorTextView, path: &Path) -> Source {
    let trusted = view.workspace().is_some_and(|workspace| {
        workspace.is_trusted() && workspace.project_root().is_some_and(|root| path.starts_with(root))
    });
    Source {
        place: ide_ui_git::place(path),
        trusted,
    }
}

/// What a comparison found and read.
struct Answer {
    head: Head,
    index: Option<Index>,
    found: compare::Found,
}

fn start(view: &EditorTextView) {
    let snapshot = view.document().snapshot();
    let (request, asked, head, index, previous) = {
        let mut marks = view.ivars().marks.borrow_mut();
        if marks.running.is_some() {
            return;
        }
        let Some(request) = marks.pending.take() else { return };
        marks.running = Some(request);
        marks.following = Some(Since::new(snapshot.revision()));
        let previous = marks
            .since
            .as_ref()
            .and_then(|since| since.reaching(snapshot.revision()))
            .filter(|_| request == Request::Compare && marks.revision.is_some())
            .map(|touched| (marks.hunks.clone(), touched.clone()));
        (request, marks.asked, marks.head.clone(), marks.index.clone(), previous)
    };
    let path = view.document().path().map(Path::to_path_buf);
    let source = path.as_deref().map(|path| source(view, path));
    let editor = MainThreadBound::new(Weak::from(view), view.mtm());
    let queued = ide_core::lane::WORK.ask(
        move || {
            let (head, index) = match (request, path, source) {
                (Request::Compare, _, _) => (head?, index),
                (Request::Reload, Some(path), Some(source)) => compare::read(&path, head, &source, snapshot.base())?,
                (_, Some(path), Some(source)) => compare::read(&path, None, &source, snapshot.base())?,
                _ => return None,
            };
            let base = index.as_ref().map_or(&head.text, |index| &index.text);
            let previous = previous.as_ref().map(|(hunks, touched)| (hunks.as_slice(), touched));
            let found = compare::compare(base, &snapshot, previous);
            Some(Answer { head, index, found })
        },
        move |answer| {
            main_soon(move || {
                let Some(view) = MainThreadMarker::new().and_then(|mtm| editor.get(mtm).load()) else {
                    return;
                };
                if view.window().is_some() {
                    deliver(&view, asked, answer);
                } else {
                    view.ivars().marks.borrow_mut().set_aside();
                }
            })
        },
    );
    if queued.is_err() {
        let mut marks = view.ivars().marks.borrow_mut();
        marks.running = None;
        marks.pending = Some(request);
        let editor = MainThreadBound::new(Weak::from(view), view.mtm());
        crate::util::main_after(Duration::from_millis(50), move || {
            if let Some(view) = MainThreadMarker::new().and_then(|mtm| editor.get(mtm).load())
                && view.window().is_some()
            {
                start(&view);
            }
        });
    }
}

fn deliver(view: &EditorTextView, asked: u64, answer: Option<Option<Answer>>) {
    let changed = {
        let mut marks = view.ivars().marks.borrow_mut();
        marks.running = None;
        let following = marks.following.take();
        if let Some(answer) = answer.filter(|_| marks.asked == asked) {
            if let Some(Answer { head, index, found }) = answer {
                marks.head = Some(head);
                marks.index = index;
                marks.hunks = found.hunks;
                marks.lines = found.lines;
                marks.revision = Some(found.revision);
                marks.since = following;
            } else {
                forget(&mut marks);
            }
            true
        } else {
            false
        }
    };
    if changed {
        super::redraw_gutter(view);
        super::blame::marks_changed(view);
    }
    start(view);
}

fn forget(marks: &mut Marks) {
    marks.head = None;
    marks.index = None;
    marks.hunks = Vec::new();
    marks.revision = None;
    marks.since = None;
}

/// Lets go of the committed text and the hunks of an editor that closes (E327).
pub(crate) fn release(view: &EditorTextView) {
    dismiss(view);
    let mut marks = view.ivars().marks.borrow_mut();
    marks.asked += 1;
    marks.pending = None;
    forget(&mut marks);
    marks.shown = None;
}

/// The bytes of the committed and the staged text the editor holds beside its document, for the app's memory
/// accounting (E315).
pub(crate) fn held(view: &EditorTextView) -> usize {
    let marks = view.ivars().marks.borrow();
    marks.head.as_ref().map_or(0, |head| head.apart) + marks.index.as_ref().map_or(0, |index| index.apart)
}

fn clear(view: &EditorTextView) {
    {
        let mut marks = view.ivars().marks.borrow_mut();
        marks.asked += 1;
        marks.pending = None;
        forget(&mut marks);
    }
    super::redraw_gutter(view);
}

/// The hunk that `line`, counted from 0, belongs to, with how it is marked there.
fn hunk_at(hunks: &[LineHunk], lines: usize, line: usize) -> Option<(&LineHunk, Mark)> {
    let after = hunks.partition_point(|h| h.new.start <= line);
    if let Some(hunk) = hunks[..after].iter().rev().find(|h| h.new.contains(&line)) {
        return Some((hunk, kind(hunk)));
    }
    let removed = |at: usize| {
        hunks[hunks.partition_point(|h| h.new.start < at)..]
            .iter()
            .take_while(|h| h.new.start == at)
            .find(|h| h.new.is_empty())
    };
    if let Some(hunk) = removed(line) {
        return Some((hunk, Mark::RemovedAbove));
    }
    removed(line + 1)
        .filter(|_| line + 1 >= lines)
        .map(|hunk| (hunk, Mark::RemovedBelow))
}

/// How line `line` of the text at revision `now`, counted from 0, is marked, with the hunk that marks it.
fn marked_in(marks: &Marks, now: Revision, line: usize) -> Option<(Marked, &LineHunk)> {
    let since = marks.since.as_ref().map(|since| since.reaching(now));
    let (line, edited) = match since {
        Some(Some(touched)) => touched.back(line),
        Some(None) => (line, true),
        None => (line, false),
    };
    let stage = if marks.index.is_some() {
        Stage::Unstaged
    } else {
        Stage::Head
    };
    if let Some((hunk, mark)) = hunk_at(&marks.hunks, marks.lines, line) {
        let stale = edited || since.is_some_and(|touched| touched.is_none_or(|touched| touched.touches(&hunk.new)));
        return Some((Marked { mark, stage, stale }, hunk));
    }
    let index = marks.index.as_ref()?;
    let (hunk, mark) = hunk_at(&index.staged, index.lines, compare::to_base(&marks.hunks, line)?)?;
    let stage = Stage::Staged;
    Some((
        Marked {
            mark,
            stage,
            stale: edited,
        },
        hunk,
    ))
}

/// How `line`, counted from 0, is marked and in which tone.
pub(crate) fn marked_at(view: &EditorTextView, line: usize) -> Option<Marked> {
    let now = view.document().revision();
    marked_in(&view.ivars().marks.borrow(), now, line).map(|(marked, _)| marked)
}

/// How `line`, counted from 0, is marked.
#[cfg(feature = "minimap")]
pub(crate) fn mark_at(view: &EditorTextView, line: usize) -> Option<Mark> {
    marked_at(view, line).map(|marked| marked.mark)
}

/// The commit the marks compare against, as its full hash.
pub(crate) fn head_commit(view: &EditorTextView) -> Option<String> {
    view.ivars().marks.borrow().head.as_ref().map(|h| h.commit.to_string())
}

/// Where each line of the text, counted from 0, stands in the file of the last commit: `None` for a line added or
/// changed since, staged or not; `None` as a whole while the marks have not caught up with the text.
pub(crate) fn head_lines(view: &EditorTextView) -> Option<Vec<Option<usize>>> {
    let marks = view.ivars().marks.borrow();
    marks.head.as_ref()?;
    if marks.revision != Some(view.document().revision()) {
        return None;
    }
    let lines = map_to_head(&marks.hunks, view.document().text().line_count());
    let Some(index) = &marks.index else {
        return Some(lines);
    };
    let staged = map_to_head(&index.staged, index.lines + 1);
    Some(
        lines
            .into_iter()
            .map(|line| line.and_then(|line| staged.get(line).copied().flatten()))
            .collect(),
    )
}

/// For `lines` lines of a text whose differences from an earlier one are `hunks`, the earlier line of each.
fn map_to_head(hunks: &[LineHunk], lines: usize) -> Vec<Option<usize>> {
    let mut out = Vec::with_capacity(lines);
    let mut shift: isize = 0;
    let mut hunks = hunks.iter().peekable();
    for line in 0..lines {
        while let Some(hunk) = hunks.peek() {
            let new = &hunk.new;
            let ended = if new.is_empty() {
                new.start <= line
            } else {
                new.end <= line
            };
            if !ended {
                break;
            }
            shift += isize::try_from(hunk.old.len()).unwrap_or(0) - isize::try_from(new.len()).unwrap_or(0);
            hunks.next();
        }
        let changed = hunks.peek().is_some_and(|hunk| hunk.new.contains(&line));
        out.push(if changed {
            None
        } else {
            usize::try_from(isize::try_from(line).unwrap_or(0) + shift).ok()
        });
    }
    out
}

/// Draws `marked` at the right edge of `row` in the line number column, which is `width` wide: a staged change
/// hollow, a stale one faint.
pub(crate) fn draw(marked: Marked, row: NSRect, width: f64) {
    let color = marked.mark.color();
    let color = if marked.stale {
        color.colorWithAlphaComponent(0.4)
    } else {
        color
    };
    let path = match marked.mark {
        Mark::Added | Mark::Modified => {
            let bar = NSRect::new(
                NSPoint::new(width - 4.0, row.origin.y),
                NSSize::new(3.0, row.size.height),
            );
            objc2_app_kit::NSBezierPath::bezierPathWithRect(bar)
        }
        Mark::RemovedAbove | Mark::RemovedBelow => {
            let y = if marked.mark == Mark::RemovedAbove {
                row.origin.y
            } else {
                row.origin.y + row.size.height
            };
            let path = objc2_app_kit::NSBezierPath::bezierPath();
            path.moveToPoint(NSPoint::new(width - 7.0, y - 4.0));
            path.lineToPoint(NSPoint::new(width - 1.0, y));
            path.lineToPoint(NSPoint::new(width - 7.0, y + 4.0));
            path.closePath();
            path
        }
    };
    if marked.stage == Stage::Staged {
        color.colorWithAlphaComponent(0.3).setFill();
        path.fill();
        color.setStroke();
        path.setLineWidth(1.0);
        path.stroke();
    } else {
        color.setFill();
        path.fill();
    }
}

/// The editors whose file lies below `root` look at their commit and index again.
pub(crate) fn git_changed(root: &Path) {
    for view in super::all_editors() {
        if view.document().path().is_some_and(|p| p.starts_with(root)) {
            schedule_head(&view);
        }
    }
}

/// The lines `lines` of `text`, as one string.
fn lines_of(text: &ide_document::Text, lines: &Range<usize>) -> String {
    (lines.start..lines.end).filter_map(|line| text.line(line)).collect()
}

#[cfg(test)]
mod tests {
    use ide_document::Text;
    use ide_document::line_diff::line_hunks;

    use super::*;

    fn hunks(old: &str, new: &str) -> (Vec<LineHunk>, usize) {
        let new = Text::new(new);
        (
            line_hunks(&Text::new(old), &new),
            ide_document::line_diff::line_total(&new),
        )
    }

    #[test]
    fn lines_are_marked_by_the_hunk_they_belong_to() {
        let (found, lines) = hunks("a\nb\nc\nd\n", "a\nB\nc\nnew\nd\n");
        assert_eq!(hunk_at(&found, lines, 1).map(|(_, m)| m), Some(Mark::Modified));
        assert_eq!(hunk_at(&found, lines, 3).map(|(_, m)| m), Some(Mark::Added));
        assert_eq!(hunk_at(&found, lines, 0), None);
        let (found, lines) = hunks("a\nb\nc\n", "a\nc\n");
        assert_eq!(hunk_at(&found, lines, 1).map(|(_, m)| m), Some(Mark::RemovedAbove));
        let (found, lines) = hunks("a\nb\n", "a\n");
        assert_eq!(
            hunk_at(&found, lines, 0).map(|(_, m)| m),
            Some(Mark::RemovedBelow),
            "a removal behind the last line marks that line"
        );
    }

    #[test]
    fn each_line_finds_its_committed_line_and_changed_ones_none() {
        let (found, _) = hunks("a\nb\nc\nd\ne\n", "a\nB\nc\nnew\nmore\nd\ne\n");
        assert_eq!(
            map_to_head(&found, 7),
            vec![Some(0), None, Some(2), None, None, Some(3), Some(4)]
        );
        let (found, _) = hunks("a\nb\nc\nd\n", "a\nd\n");
        assert_eq!(
            map_to_head(&found, 2),
            vec![Some(0), Some(3)],
            "lines after a removal move up"
        );
        let (found, _) = hunks("a\n", "a\n");
        assert_eq!(map_to_head(&found, 1), vec![Some(0)]);
        let (found, _) = hunks("a\nb\n", "x\na\nb\n");
        assert_eq!(map_to_head(&found, 3), vec![None, Some(0), Some(1)]);
    }

    fn marks(head: &str, index: Option<&str>, text: &str) -> Marks {
        let head = Head::new("c1".into(), head, None);
        let index = index.map(|index| Index::new(index, None, &head));
        let base = index.as_ref().map_or(&head.text, |index| &index.text);
        let (hunks, lines) = (
            line_hunks(base, &Text::new(text)),
            ide_document::line_diff::line_total(&Text::new(text)),
        );
        Marks {
            head: Some(head),
            index,
            hunks,
            lines,
            revision: Some(Revision::FIRST),
            since: Some(Since::new(Revision::FIRST)),
            ..Marks::default()
        }
    }

    #[test]
    fn a_comparison_that_ends_without_a_window_lets_the_next_one_start() {
        let mut marks = Marks {
            running: Some(Request::Reload),
            pending: Some(Request::Compare),
            ..Marks::default()
        };
        marks.set_aside();
        assert!(marks.running.is_none());
        assert!(marks.pending == Some(Request::Reload));
        marks.set_aside();
        assert!(marks.pending == Some(Request::Reload));
    }

    #[test]
    fn staged_and_unstaged_changes_are_marked_in_their_own_tone() {
        let marks = marks("a\nb\nc\nd\n", Some("a\nB\nc\nd\n"), "a\nB\nc\nD\n");
        let at = |line| marked_in(&marks, Revision::FIRST, line).map(|(m, _)| (m.mark, m.stage, m.stale));
        assert_eq!(at(0), None);
        assert_eq!(at(1), Some((Mark::Modified, Stage::Staged, false)));
        assert_eq!(at(3), Some((Mark::Modified, Stage::Unstaged, false)));
        let unstaged_wins = marks_with_both();
        assert_eq!(
            marked_in(&unstaged_wins, Revision::FIRST, 1).map(|(m, _)| m.stage),
            Some(Stage::Unstaged),
            "a staged line changed again shows what is not staged"
        );
    }

    fn marks_with_both() -> Marks {
        marks("a\nb\nc\n", Some("a\nB\nc\n"), "a\nBB\nc\n")
    }

    #[test]
    fn without_the_index_the_marks_compare_with_the_commit() {
        let marks = marks("a\nb\n", None, "a\nB\nnew\n");
        assert_eq!(
            marked_in(&marks, Revision::FIRST, 1).map(|(m, _)| (m.mark, m.stage)),
            Some((Mark::Modified, Stage::Head))
        );
    }

    #[test]
    fn committed_lines_come_whole_with_their_breaks() {
        assert_eq!(lines_of(&Text::new("a\nb\nc"), &(1..3)), "b\nc");
        assert_eq!(lines_of(&Text::new("a\r\nb\r\n"), &(0..1)), "a\r\n");
    }
}
