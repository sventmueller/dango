//! The order's diff for acceptance in its tab (E224): by file, each hunk kept or dropped, the reviewer's findings
//! beside the hunks they are about. At high risk, looking through every file counts as opening the diff (C55), which
//! "Abnehmen" waits for.

use std::path::{Path, PathBuf};

use ide_factory::{HunkId, InputKind};
use ide_ui_git::review::{ReviewDiff, ReviewExcerpt, ReviewFile, ReviewHunk, ReviewOwner};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker};

use super::OrderTab;
use crate::host::host;
use crate::model::detail::{AcceptBlock, Command, Detail};

/// How tall the review stands in the tab, which scrolls itself.
const HEIGHT: f64 = 480.0;

/// Tells the tab what the user did in the review.
struct Reviewer {
    tab: objc2::rc::Weak<OrderTab>,
}

impl ReviewOwner for Reviewer {
    fn hunk_toggled(&self, id: &str, accepted: bool) {
        if let Some(tab) = self.tab.load() {
            tab.hunk_toggled(id, accepted);
        }
    }

    fn file_viewed(&self, path: &Path, viewed: bool) {
        if let Some(tab) = self.tab.load() {
            tab.file_viewed(path, viewed);
        }
    }

    /// An excerpt of the order's worktree, while the order waits for acceptance; each save is a new state.
    fn excerpt(&self, diff: &ide_git::FileDiff, h: usize) -> Option<ReviewExcerpt> {
        let tab = self.tab.load()?;
        if !tab.detail().is_some_and(|d| d.can(Command::Accept)) {
            return None;
        }
        let file = diff.new_path.as_deref()?;
        let hunk = diff.hunks.get(h)?;
        let start = usize::try_from(hunk.new_start).ok()?;
        let lines = start..start + usize::try_from(hunk.new_count).ok()?;
        let edited = objc2::rc::Weak::from(&*tab);
        let saved = Box::new(move || {
            if let Some(tab) = edited.load() {
                tab.edited();
            }
        });
        let (view, height) = host().excerpt(tab.window().id(), (tab.root(), tab.order()), file, lines, saved)?;
        Some(ReviewExcerpt { view, height })
    }

    fn excerpt_closing(&self, view: &objc2_app_kit::NSView, then: Box<dyn FnOnce(bool)>) {
        host().excerpt_closing(view, then);
    }

    fn excerpt_closed(&self, view: &objc2_app_kit::NSView) {
        host().excerpt_closed(view);
    }
}

/// Opens the tab of the order `id` at its diff, for an order whose worktree no other view reaches.
pub(crate) fn open_review(target: &crate::actions::Target, id: &ide_factory::OrderId) {
    if !super::open(target, id) {
        return;
    }
    let Some(state) = target.state() else { return };
    let window = target.window();
    if let Some(tab) = (state.orders.live().into_iter()).find(|tab| tab.window() == window && tab.order() == id)
        && let Some(review) = tab.ivars().review.get()
    {
        review.scrollRectToVisible(review.bounds());
    }
}

impl OrderTab {
    /// The review, made the first time it shows.
    pub(crate) fn review(&self) -> &Retained<ReviewDiff> {
        self.ivars().review.get_or_init(|| {
            let mtm = MainThreadMarker::from(self);
            let review = ReviewDiff::new(
                mtm,
                Box::new(Reviewer {
                    tab: objc2::rc::Weak::from(self),
                }),
            );
            ide_ui_common::util::activate([review.heightAnchor().constraintEqualToConstant(HEIGHT)]);
            review
        })
    }

    /// Shows the order's diff as last read, with what the user dropped and looked through so far.
    pub(crate) fn show_review(&self, detail: &Detail) {
        let rejected = self.ivars().rejected.borrow();
        let viewed = self.ivars().viewed.borrow();
        let files = host()
            .review_files(self.root(), self.order())
            .into_iter()
            .map(|(diff, ids)| {
                let path = diff
                    .new_path
                    .clone()
                    .or_else(|| diff.old_path.clone())
                    .unwrap_or_default();
                let ranges: Vec<(u32, u32)> = diff.hunks.iter().map(|h| (h.new_start, h.new_count)).collect();
                let notes = detail.report().hunk_notes(&path.to_string_lossy(), &ranges);
                let hunks = ids
                    .into_iter()
                    .zip(notes)
                    .map(|(id, notes)| {
                        let kept = !rejected.contains(&id);
                        ReviewHunk::new(id.0, kept, notes)
                    })
                    .collect();
                ReviewFile::new(diff, hunks, viewed.contains(&path))
            })
            .collect();
        drop((rejected, viewed));
        let review = self.review();
        review.update(files);
        review.set_enabled(detail.can(Command::Accept));
    }

    /// The user saved an edit in the review: what they looked through is to be looked through again, and the factory
    /// commits the new state and reviews it again (E368).
    fn edited(&self) {
        self.ivars().viewed.borrow_mut().clear();
        let refused = host().send(self.root(), InputKind::Edited(self.order().clone()));
        crate::actions::refusals(&self.ivars().target, &refused);
        self.reload();
    }

    fn hunk_toggled(&self, id: &str, accepted: bool) {
        let id = HunkId(id.to_string());
        let mut rejected = self.ivars().rejected.borrow_mut();
        if accepted {
            rejected.remove(&id);
        } else {
            rejected.insert(id);
        }
    }

    /// Marks `path` as looked through, or not; once every file is, at high risk, the factory hears the diff was read.
    fn file_viewed(&self, path: &Path, viewed: bool) {
        {
            let mut seen = self.ivars().viewed.borrow_mut();
            if viewed {
                seen.insert(PathBuf::from(path));
            } else {
                seen.remove(path);
            }
        }
        let waits = self
            .detail()
            .is_some_and(|d| d.accept_block() == Some(AcceptBlock::OpenDiffFirst));
        if viewed && waits && self.review().all_viewed() {
            let refused = host().send(self.root(), InputKind::DiffOpened(self.order().clone()));
            crate::actions::refusals(&self.ivars().target, &refused);
        }
    }
}
