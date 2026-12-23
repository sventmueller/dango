//! What an editor knows about its file's last commit and its index, and where its text differs from them.

use ide_document::line_diff::{LineHunk, Touched};
use ide_document::{Anchor, Change, Revision, Text};
use ide_git::FileDiff;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSPopover};
use splat_i18n::t;

/// What an editor knows about its file's last commit, its index and where its text differs.
#[derive(Default)]
pub(crate) struct Marks {
    pub(crate) head: Option<Head>,
    /// The file as staged, where the marks compare with it rather than with the commit.
    pub(crate) index: Option<Index>,
    /// Where the text differs from the index, or from the commit without one.
    pub(crate) hunks: Vec<LineHunk>,
    /// The lines of the text the hunks were found in, to place a removal behind the last line.
    pub(crate) lines: usize,
    /// The document's revision the hunks were found in.
    pub(crate) revision: Option<Revision>,
    /// The edits since `revision`, whose lines are stale until the next comparison.
    pub(crate) since: Option<Since>,
    /// The edits since the text the running comparison looks at.
    pub(crate) following: Option<Since>,
    /// Counts questions, so that the answer to an older one is dropped.
    pub(crate) asked: u64,
    pub(crate) running: Option<Request>,
    pub(crate) pending: Option<Request>,
    pub(crate) popover: Option<Retained<NSPopover>>,
    /// The hunk the popover shows.
    pub(crate) shown: Option<Shown>,
}

impl Marks {
    /// The running comparison ends unseen, as its editor has no window; it runs again with the next one asked for.
    pub(crate) fn set_aside(&mut self) {
        if let Some(running) = self.running.take() {
            self.pending = Some(self.pending.map_or(running, |pending| pending.max(running)));
        }
        self.following = None;
    }

    /// The text the hunks compare with.
    pub(crate) fn base(&self) -> Option<&ide_document::Text> {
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

    pub(crate) fn description(self) -> &'static str {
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

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Request {
    Compare,
    Reload,
    Force,
}

/// The file in the last commit, as the marks compare against it.
#[derive(Clone)]
pub(crate) struct Head {
    pub(crate) commit: String,
    pub(crate) text: Text,
    /// The bytes `text` holds beside the document: none where it is the text the file held, as it mostly is.
    pub(crate) apart: usize,
    /// Whether `text` is byte for byte what git holds, so that a patch from it applies: UTF-8 without a byte order mark.
    pub(crate) exact: bool,
}

/// The file as staged, which the marks of a folder the user trusts compare the text with (E365).
#[derive(Clone)]
pub(crate) struct Index {
    pub(crate) text: Text,
    pub(crate) apart: usize,
    /// Where the index differs from the last commit, in lines of the index.
    pub(crate) staged: Vec<LineHunk>,
    pub(crate) lines: usize,
    /// Whether `text` is byte for byte what the index holds, as [`Head::exact`] says it of the commit.
    pub(crate) exact: bool,
}

/// The edits of a document since a comparison, one revision after the other; `lost` once one was missed, after which
/// only a whole comparison holds.
#[derive(Clone)]
pub(crate) struct Since {
    pub(crate) touched: Touched,
    pub(crate) at: Revision,
    pub(crate) lost: bool,
}

impl Since {
    pub(crate) fn new(revision: Revision) -> Since {
        Since {
            touched: Touched::default(),
            at: revision,
            lost: false,
        }
    }

    pub(crate) fn note(&mut self, change: &Change) {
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
    pub(crate) fn reaching(&self, revision: Revision) -> Option<&Touched> {
        (!self.lost && self.at == revision).then_some(&self.touched)
    }
}

/// The hunk a popover shows and what its buttons need.
pub(crate) struct Shown {
    pub(crate) marked: Marked,
    /// The lines the hunk replaced, in the commit or the index.
    pub(crate) base_lines: String,
    /// The hunk's lines in the text, which a revert replaces and a stage takes; none for a staged hunk.
    pub(crate) range: Option<(Anchor, Anchor)>,
    /// What staging or unstaging the hunk applies to the index, where git may run.
    pub(crate) patch: Option<Patch>,
}

/// A hunk as `git apply --cached` takes it, with the commit and the index it was found against.
#[derive(Clone)]
pub(crate) struct Patch {
    /// The hunk without context and without the file's path, which the repository gives.
    pub(crate) diff: FileDiff,
    pub(crate) commit: String,
    pub(crate) index: Text,
}
