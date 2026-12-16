//! The bar after a turn, „N Dateien geändert · Prüfen“ (E356), and the review it opens: the turn's diff from its
//! checkpoint, read on a worker thread through the folder's store, so also on a remote workspace's server. The user
//! unticks parts to take them back; a file open with unsaved changes is asked about and never written over, a part
//! whose file changed since cannot be taken back, and each rejection can be undone until the next turn begins. A
//! double click opens a hunk as an editable excerpt of its file (E368).

mod sheet;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

use dispatch2::MainThreadBound;
use ide_agent_host::turn_review::{self, TurnReview};
use ide_core::explain::Explained;
use ide_git::{Checkpoint, CheckpointKind, CommitId, FileDiff};
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::util::main_soon;
use ide_ui_git::review::{ReviewExcerpt, ReviewFile, ReviewHunk, ReviewOwner};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSAlertFirstButtonReturn, NSColor, NSStackView, NSTextField, NSView};
use splat_i18n::{t, tf};

use super::store_for;
use crate::tab::AgentTab;
use crate::{style, ui};

pub(crate) use sheet::Target;

/// The review of the last turn as the tab shows it.
struct Shown {
    /// The folder the turn's paths are relative to.
    root: PathBuf,
    review: TurnReview,
    /// The files the user marked as looked through.
    viewed: BTreeSet<PathBuf>,
}

/// The bar above the composer after a turn that changed files, and the review it opens.
pub(crate) struct TurnBar {
    view: Retained<NSStackView>,
    label: Retained<NSTextField>,
    target: Retained<Target>,
    shown: RefCell<Option<Shown>>,
    /// The checkpoint whose review is being read, so that an answer for an older turn is dropped.
    awaited: RefCell<Option<CommitId>>,
    sheet: RefCell<Option<sheet::Sheet>>,
    /// Whether taking back or its undo runs, during which neither starts again.
    busy: Cell<bool>,
}

impl TurnBar {
    /// The bar, hidden until a turn changed files.
    pub(crate) fn new(mtm: MainThreadMarker) -> TurnBar {
        let target = Target::new(mtm);
        let color = NSColor::secondaryLabelColor();
        let icon = ui::icon(mtm, "doc.badge.ellipsis", t("Geänderte Dateien"), 12.0, &color);
        let label = ui::label(mtm, "", &style::chat_small(), &color);
        let separator = ui::label(mtm, "·", &style::chat_small(), &color);
        let check = ui::link(mtm, t("Prüfen"), &target, sel!(ideTurnReviewOpen:), 0);
        let row = ui::row(mtm, 6.0, &[&icon, &label, &separator, &check, &ui::spacer(mtm)]);
        row.setHidden(true);
        TurnBar {
            view: row,
            label,
            target,
            shown: RefCell::new(None),
            awaited: RefCell::new(None),
            sheet: RefCell::new(None),
            busy: Cell::new(false),
        }
    }

    pub(crate) fn view(&self) -> &NSView {
        &self.view
    }

    /// Lets the bar's controls reach `tab`, once it is shared.
    pub(crate) fn attach(&self, tab: Weak<AgentTab>) {
        self.target.attach(tab);
    }

    fn show(&self, files: usize) {
        let text = if files == 1 {
            t("Eine Datei geändert").to_string()
        } else {
            tf("{} Dateien geändert", &[&files.to_string()])
        };
        self.label.setStringValue(&ide_ui_common::util::ns(&text));
        self.view.setHidden(files == 0);
    }
}

/// Runs `then` with `tab` on the main thread once the answer of a worker thread comes, if the tab is still open.
fn back_on_main<R: Send + 'static>(
    tab: &AgentTab,
    then: impl FnOnce(&AgentTab, R) + 'static,
) -> impl FnOnce(R) + Send + 'static {
    let bound = MainThreadBound::new((tab.me.borrow().clone(), then), tab.mtm);
    move |answer| {
        main_soon(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let (tab, then) = bound.into_inner(mtm);
            if let Some(tab) = tab.upgrade() {
                then(&tab, answer);
            }
        });
    }
}

/// A new turn of `tab` begins: the last turn's bar and review go, and with them what could undo its rejections.
pub(crate) fn turn_started(tab: &AgentTab) {
    let bar = &tab.turn_bar;
    bar.awaited.replace(None);
    bar.shown.replace(None);
    bar.busy.set(false);
    bar.show(0);
    let open = bar.sheet.borrow_mut().take();
    if let Some(open) = open {
        open.end();
    }
}

/// The turn `checkpoint` of `tab` started ended: the bar shows how many files it changed, once its diff is read.
pub(crate) fn turn_finished(tab: &AgentTab, checkpoint: &Checkpoint) {
    if checkpoint.kind != CheckpointKind::Turn || !checkpoint.finished {
        return;
    }
    let Some(state) = tab.agents() else { return };
    tab.turn_bar.awaited.replace(Some(checkpoint.commit.clone()));
    let read = checkpoint.clone();
    type Read = (Checkpoint, PathBuf, Vec<FileDiff>, Vec<Vec<bool>>);
    let done = back_on_main(tab, |tab: &AgentTab, answer: Result<Read, Explained>| match answer {
        Ok((checkpoint, root, files, fits)) => read_now(tab, checkpoint, root, files, &fits),
        Err(error) => ide_core::diag::report("reading the changes of a turn", error.0),
    });
    store_for(&state, &tab.cwd).read(
        move |c| {
            let files = c.turn_diff(&read)?;
            let fits = c.rejectable(&read, &files)?;
            Ok((read, c.root().to_path_buf(), files, fits))
        },
        done,
    );
}

fn read_now(tab: &AgentTab, checkpoint: Checkpoint, root: PathBuf, files: Vec<FileDiff>, fits: &[Vec<bool>]) {
    let bar = &tab.turn_bar;
    if bar.awaited.borrow().as_ref() != Some(&checkpoint.commit) {
        return;
    }
    bar.awaited.replace(None);
    let count = files.len();
    let review = TurnReview::new(checkpoint, files, fits);
    bar.shown.replace(Some(Shown {
        root,
        review,
        viewed: BTreeSet::new(),
    }));
    bar.show(count);
}

/// The files of `review` as the review view shows them, with `viewed` marked as looked through.
pub(crate) fn review_files(review: &TurnReview, viewed: &BTreeSet<PathBuf>) -> Vec<ReviewFile> {
    review
        .files()
        .iter()
        .enumerate()
        .map(|(f, diff)| {
            let hunks = review
                .entries(f)
                .into_iter()
                .map(|entry| ReviewHunk::new(entry.id, entry.accepted, entry.notes).with_locked(entry.locked))
                .collect();
            ReviewFile::new(diff.clone(), hunks, viewed.contains(diff.path()))
        })
        .collect()
}

/// Opens the review of the last turn of `tab`, after reading again which parts still fit.
pub(crate) fn open(tab: &AgentTab) {
    let Some(state) = tab.agents() else { return };
    let Some((checkpoint, files)) =
        (tab.turn_bar.shown.borrow().as_ref()).map(|s| (s.review.checkpoint().clone(), s.review.files().to_vec()))
    else {
        return;
    };
    let commit = checkpoint.commit.clone();
    let done = back_on_main(tab, move |tab: &AgentTab, fits: Result<Vec<Vec<bool>>, Explained>| {
        if !shows(tab, &commit) {
            return;
        }
        match fits {
            Ok(fits) => {
                if let Some(shown) = tab.turn_bar.shown.borrow_mut().as_mut() {
                    shown.review.refit(&fits);
                }
            }
            Err(error) => ide_core::diag::report("checking the changes of a turn", error.0),
        }
        show_sheet(tab);
    });
    store_for(&state, &tab.cwd).read(move |c| c.rejectable(&checkpoint, &files), done);
}

fn show_sheet(tab: &AgentTab) {
    if tab.turn_bar.sheet.borrow().is_some() {
        refresh(tab);
        return;
    }
    let Some(window) = tab.root.window() else { return };
    let owner = ThreadReviewer {
        tab: tab.me.borrow().clone(),
    };
    let sheet = sheet::Sheet::new(tab.mtm, &tab.turn_bar.target, Box::new(owner));
    sheet.begin(&window);
    tab.turn_bar.sheet.replace(Some(sheet));
    refresh(tab);
}

/// Whether `tab` still shows the review of the turn of `commit`, which an answer of a worker thread is for.
fn shows(tab: &AgentTab, commit: &CommitId) -> bool {
    (tab.turn_bar.shown.borrow().as_ref()).is_some_and(|shown| &shown.review.checkpoint().commit == commit)
}

/// Shows the review's state in the open sheet of `tab`.
fn refresh(tab: &AgentTab) {
    let bar = &tab.turn_bar;
    let shown = bar.shown.borrow();
    let sheet = bar.sheet.borrow();
    let (Some(shown), Some(sheet)) = (shown.as_ref(), sheet.as_ref()) else {
        return;
    };
    sheet.show(
        review_files(&shown.review, &shown.viewed),
        !shown.review.marked().is_empty(),
        shown.review.can_undo(),
        bar.busy.get(),
    );
}

/// Closes the review of `tab` once each of its excerpts may close; none closes while one the user asked about stays.
pub(crate) fn done(tab: &AgentTab) {
    let Some(views) = tab.turn_bar.sheet.borrow().as_ref().map(sheet::Sheet::excerpts) else {
        return;
    };
    let me = tab.me.borrow().clone();
    ask_all(
        views,
        Box::new(move |all| {
            let Some(tab) = me.upgrade().filter(|_| all) else {
                return;
            };
            let sheet = tab.turn_bar.sheet.borrow_mut().take();
            if let Some(sheet) = sheet {
                sheet.end();
            }
        }),
    );
}

/// Asks whether each of `views`, excerpts, may close, one after the other; `then` hears whether all may.
fn ask_all(mut views: Vec<Retained<NSView>>, then: Box<dyn FnOnce(bool)>) {
    let Some(view) = views.pop() else {
        return then(true);
    };
    let next = Box::new(move |may: bool| {
        if may {
            ask_all(views, then);
        } else {
            then(false);
        }
    });
    crate::host::host().excerpt_closing(&view, next);
}

/// The paths of the editors with unsaved changes; the review compares them with its files through links.
fn unsaved_paths() -> Vec<PathBuf> {
    (crate::host::host().unsaved_buffers(Path::new("/")).into_iter())
        .map(|(path, _)| path)
        .collect()
}

/// Takes back the parts of the last turn of `tab` the user unticked, after asking about files open with unsaved
/// changes, which are never written over.
pub(crate) fn reject(tab: &AgentTab) {
    let Some(state) = tab.agents() else { return };
    if tab.turn_bar.busy.get() {
        return;
    }
    let blocked = {
        let shown = tab.turn_bar.shown.borrow();
        let Some(shown) = shown.as_ref() else { return };
        shown.review.unsaved_among(&shown.root, &unsaved_paths())
    };
    if !blocked.is_empty() {
        if !take_back_without(tab, &blocked) {
            return;
        }
        if let Some(shown) = tab.turn_bar.shown.borrow_mut().as_mut() {
            shown.review.keep_files(&shown.root, &blocked);
        }
    }
    let request = tab.turn_bar.shown.borrow().as_ref().and_then(|shown| {
        let marked = shown.review.marked();
        (!marked.is_empty()).then(|| (shown.review.checkpoint().clone(), shown.review.files().to_vec(), marked))
    });
    let Some(request) = request else {
        refresh(tab);
        return;
    };
    let (checkpoint, files, marked) = request;
    let commit = checkpoint.commit.clone();
    let done = back_on_main(tab, move |tab: &AgentTab, outcome: Result<_, Explained>| {
        if !shows(tab, &commit) {
            return;
        }
        tab.turn_bar.busy.set(false);
        refresh(tab);
        let outcome: Vec<(usize, Vec<usize>, Result<ide_git::Rejection, Explained>)> = match outcome {
            Ok(outcome) => outcome,
            Err(error) => return failed(tab, t("Verwerfen fehlgeschlagen"), &error.0),
        };
        let refused = outcome.iter().filter(|(_, _, r)| r.is_err()).count();
        let touched: Vec<PathBuf> = (outcome.iter())
            .filter_map(|(_, _, r)| r.as_ref().ok())
            .flat_map(ide_git::Rejection::paths)
            .collect();
        if let Some(shown) = tab.turn_bar.shown.borrow_mut().as_mut() {
            shown.review.took_back(outcome);
            reread(&shown.root, &touched);
        }
        refresh(tab);
        if refused > 0 {
            let text = t("Die Datei hat sich seit dem Zug geändert und wird nicht überschrieben.");
            failed(
                tab,
                &tf("{} Abschnitte ließen sich nicht verwerfen.", &[&refused.to_string()]),
                text,
            );
        }
    });
    tab.turn_bar.busy.set(true);
    refresh(tab);
    store_for(&state, &tab.cwd).read(
        move |c| Ok(turn_review::take_back(c, &checkpoint, &files, marked)),
        done,
    );
}

/// Asks whether to take back the other parts while the files `blocked` are open with unsaved changes.
fn take_back_without(tab: &AgentTab, blocked: &[PathBuf]) -> bool {
    let names: Vec<String> = blocked.iter().take(12).map(|p| p.display().to_string()).collect();
    let alert = Alert::new(
        tab.mtm,
        &tf(
            "{} betroffene Dateien haben ungesicherte Änderungen.",
            &[&blocked.len().to_string()],
        ),
    )
    .informative(&format!(
        "{}\n\n{}",
        names.join("\n"),
        t("Sie werden nicht überschrieben. Sichere sie zuerst, oder verwirf nur die Abschnitte der anderen Dateien.")
    ))
    .button(t("Nur die anderen verwerfen"), Role::Plain)
    .button(t("Abbrechen"), Role::CancelOnEscape);
    alert.run_modal() == NSAlertFirstButtonReturn
}

/// Brings back what the latest rejection of the last turn of `tab` took, if the files are still as it left them.
pub(crate) fn undo(tab: &AgentTab) {
    let Some(state) = tab.agents() else { return };
    if tab.turn_bar.busy.get() {
        return;
    }
    let (rejections, commit, blocked) = match tab.turn_bar.shown.borrow().as_ref() {
        Some(shown) if shown.review.can_undo() => (
            shown.review.to_undo(),
            shown.review.checkpoint().commit.clone(),
            shown.review.unsaved_to_undo(&shown.root, &unsaved_paths()),
        ),
        _ => return,
    };
    if !blocked.is_empty() {
        let names: Vec<String> = blocked.iter().take(12).map(|p| p.display().to_string()).collect();
        let title = tf(
            "{} betroffene Dateien haben ungesicherte Änderungen.",
            &[&blocked.len().to_string()],
        );
        return failed(tab, &title, &names.join("\n"));
    }
    let touched: Vec<PathBuf> = rejections.iter().flat_map(ide_git::Rejection::paths).collect();
    let sent = rejections.clone();
    let done = back_on_main(
        tab,
        move |tab: &AgentTab, results: Result<Vec<Result<(), Explained>>, Explained>| {
            if !shows(tab, &commit) {
                return;
            }
            tab.turn_bar.busy.set(false);
            refresh(tab);
            let results = match results {
                Ok(results) => results,
                Err(error) => return failed(tab, t("Verwerfen rückgängig fehlgeschlagen"), &error.0),
            };
            if let Some(shown) = tab.turn_bar.shown.borrow_mut().as_mut() {
                shown.review.undone(&sent, &results);
                reread(&shown.root, &touched);
            }
            refresh(tab);
            if let Some(Err(why)) = results.iter().find(|r| r.is_err()) {
                failed(tab, t("Verwerfen rückgängig fehlgeschlagen"), &why.0);
            }
        },
    );
    tab.turn_bar.busy.set(true);
    refresh(tab);
    store_for(&state, &tab.cwd).read(move |c| Ok(turn_review::bring_back(c, &rejections)), done);
}

/// The editors of `paths`, relative to `root`, take what changed on disk.
fn reread(root: &Path, paths: &[PathBuf]) {
    let host = crate::host::host();
    for path in paths {
        host.reread_file(&root.join(path));
    }
}

fn failed(tab: &AgentTab, title: &str, text: &str) {
    let alert = Alert::new(tab.mtm, title).informative(text);
    match tab.root.window() {
        Some(window) => alert.sheet(&window, |_| {}),
        None => {
            alert.run_modal();
        }
    }
}

/// The review of a thread's turn as the review view's owner, which reaches its tab weakly.
struct ThreadReviewer {
    tab: Weak<AgentTab>,
}

impl ThreadReviewer {
    fn tab(&self) -> Option<Rc<AgentTab>> {
        self.tab.upgrade()
    }
}

impl ReviewOwner for ThreadReviewer {
    fn hunk_toggled(&self, id: &str, accepted: bool) {
        let Some(tab) = self.tab() else { return };
        if let Some(shown) = tab.turn_bar.shown.borrow_mut().as_mut() {
            shown.review.toggle(id, accepted);
        }
        refresh(&tab);
    }

    fn file_viewed(&self, path: &Path, viewed: bool) {
        let Some(tab) = self.tab() else { return };
        if let Some(shown) = tab.turn_bar.shown.borrow_mut().as_mut() {
            if viewed {
                shown.viewed.insert(path.to_path_buf());
            } else {
                shown.viewed.remove(path);
            }
        }
    }

    fn excerpt(&self, diff: &FileDiff, h: usize) -> Option<ReviewExcerpt> {
        let tab = self.tab()?;
        let (path, lines) = {
            let shown = tab.turn_bar.shown.borrow();
            let shown = shown.as_ref()?;
            let f = shown.review.files().iter().position(|file| file == diff)?;
            (
                shown.root.join(diff.new_path.as_ref()?),
                shown.review.excerpt_lines(f, h)?,
            )
        };
        let (view, height) = crate::host::host().excerpt(tab.controller.id(), &path, lines)?;
        Some(ReviewExcerpt { view, height })
    }

    fn excerpt_closing(&self, view: &NSView, then: Box<dyn FnOnce(bool)>) {
        crate::host::host().excerpt_closing(view, then);
    }

    fn excerpt_closed(&self, view: &NSView) {
        crate::host::host().excerpt_closed(view);
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;

#[cfg(test)]
mod tests;
