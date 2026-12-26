//! The tab that shows a diff, as AppKit sees it: its table's rows and the actions of its buttons; `diff` opens the
//! tabs, reads what they show and stages their hunks.

use std::cell::{OnceCell, RefCell};
use std::path::PathBuf;

use ide_git::{ChangedFile, CommitId, LineKind};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly, define_class};
use objc2_app_kit::{NSControl, NSPasteboard, NSPasteboardTypeString, NSTableColumn, NSTableRowView, NSView};
use objc2_foundation::NSObjectProtocol;

use super::diff_view::{self, Row, Ui};
use super::lines::cells::background;
use super::lines::model::{Columns, Room};
use super::lines::{LineTable, Lined, choice};
use ide_ui_common::constant;
use ide_ui_common::source::TableRows;
use ide_ui_common::ui_size::scaled;
use ide_ui_common::util::{Observation, guarded, ns};
use ide_ui_common::workspace_host::Workspace;
use model::State;

pub(crate) mod model;

/// What a hunk button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HunkAction {
    Stage,
    Unstage,
    Discard,
}

/// What one commit of a file's history did to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Version {
    pub(crate) commit: CommitId,
    /// The file with the names it had there.
    pub(crate) file: ChangedFile,
}

/// A change that is done and only shows, never staged or discarded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Fixed {
    /// What a commit changed.
    Commit(CommitId),
    /// What a stash entry changed: its commit and its name, such as `stash@{0}`.
    Stash(CommitId, String),
    /// What a thread's worktree changed since the commit, which moves as its branch and the base do, and the thread's
    /// title.
    #[cfg(feature = "worktrees")]
    Since(RefCell<CommitId>, String),
    /// The version chosen beside it in the file's history, once one is (E567).
    Version(RefCell<Option<Version>>),
}

pub(crate) struct DiffIvars {
    pub(crate) id: u64,
    pub(crate) controller: Workspace,
    /// The workspace's base path, whose Git panel learns of changes made here.
    pub(crate) window_root: PathBuf,
    pub(crate) repo_root: PathBuf,
    /// The file, relative to the repository's root.
    pub(crate) path: PathBuf,
    pub(crate) staged: bool,
    /// The commit or stash entry whose change of the file shows.
    pub(crate) commit: Option<Fixed>,
    pub(crate) ui: OnceCell<Ui>,
    pub(crate) state: RefCell<State>,
    /// Follow the size of the text, the width and the choice of a layout.
    pub(crate) watches: OnceCell<Vec<Observation>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `DiffTab` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEGitDiffTab"]
    #[ivars = DiffIvars]
    pub(crate) struct DiffTab;

    unsafe impl NSObjectProtocol for DiffTab {}

    impl DiffTab {
        #[unsafe(method(ideDiffStageHunk:))]
        fn stage_hunk_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.hunk_action(HunkAction::Stage, tag(sender)));
        }

        #[unsafe(method(ideDiffUnstageHunk:))]
        fn unstage_hunk_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.hunk_action(HunkAction::Unstage, tag(sender)));
        }

        #[unsafe(method(ideDiffDiscardHunk:))]
        fn discard_hunk_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.hunk_action(HunkAction::Discard, tag(sender)));
        }

        #[unsafe(method(ideDiffOpenFile:))]
        fn open_file_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_file());
        }

        #[unsafe(method(ideDiffResolveConflicts:))]
        fn resolve_conflicts_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.resolve_conflicts());
        }

        #[unsafe(method(ideDiffColumns:))]
        fn columns_action(&self, sender: Option<&AnyObject>) {
            guarded((), || choice::switched(sender));
        }

        #[unsafe(method(copy:))]
        fn copy(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.copy_selection());
        }
    }
);

impl DiffTab {
    #[expect(
        clippy::expect_used,
        reason = "the view builds its parts when it is made, before anything calls this"
    )]
    pub(crate) fn ui(&self) -> &Ui {
        self.ivars().ui.get().expect("the tab builds its views in `new`")
    }

    pub(crate) fn row(&self, row: isize) -> Option<Row> {
        self.ivars().state.borrow().row(row)
    }

    /// The cell of `row` in `column`: a hunk's header across the table, or a line's number or text.
    fn line_cell(&self, column: Option<&NSTableColumn>, row: usize) -> Option<Retained<NSView>> {
        let state = self.ivars().state.borrow();
        let entry = *state.rows.get(row)?;
        let diff = state.diff.as_ref()?;
        let ui = self.ivars().ui.get()?;
        match (entry, column) {
            (Row::Hunk(index), _) => Some(diff_view::hunk_header(
                self,
                diff,
                index,
                self.ivars().staged,
                self.ivars().commit.is_some(),
            )),
            (Row::Line(h, l), Some(column)) => {
                let line = diff.hunks.get(h)?.lines.get(l)?;
                ui.lines.line_cell(column, line, state.inline.get(h, l))
            }
            (Row::Pair(..), Some(column)) => ui.lines.side_cell(column, |side| state.beside(row, side)),
            (Row::Line(..) | Row::Pair(..), None) => None,
        }
    }

    /// Tints the row view of `row` as its line's kind, and a moved line apart.
    fn tint_row(&self, view: &NSTableRowView, row: isize) {
        let moved = self
            .ivars()
            .state
            .borrow()
            .mark(row)
            .is_some_and(|mark| mark.moved.is_some());
        let kind = self.line_kind(row);
        if let Some(color) = kind.and_then(|kind| background(kind, moved)) {
            view.setBackgroundColor(&color);
        }
    }

    /// The view of `row` in two columns; a row of the unified view and a hunk's header take the table's own.
    fn row_view(&self, row: usize) -> Option<Retained<NSTableRowView>> {
        let state = self.ivars().state.borrow();
        let Some(Row::Pair(..)) = state.rows.get(row) else {
            return None;
        };
        Some(self.ui().lines.side_row(|side| state.beside(row, side)))
    }

    fn line_kind(&self, row: isize) -> Option<LineKind> {
        self.ivars().state.borrow().line_kind(row)
    }

    /// Copies the selected lines with their markers.
    fn copy_selection(&self) {
        let table = &self.ui().lines.table;
        let text = self
            .ivars()
            .state
            .borrow()
            .selection_text(|row| isize::try_from(row).is_ok_and(|r| table.isRowSelected(r)));
        if text.is_empty() {
            return;
        }
        let pasteboard = NSPasteboard::generalPasteboard();
        pasteboard.clearContents();
        pasteboard.setString_forType(&ns(&text), constant!(NSPasteboardTypeString));
    }
}

impl Lined for DiffTab {
    fn lines(&self) -> Option<&LineTable> {
        self.ivars().ui.get().map(|ui| &ui.lines)
    }

    fn relined(&self, columns: Columns, top: usize) -> Option<usize> {
        self.ivars().state.borrow_mut().relined(columns, top)
    }

    fn fit(&self) {
        self.ui().fit_text_column(self.ivars().state.borrow().diff.as_ref());
    }

    fn rooms(&self, each: &mut dyn FnMut(usize, Room)) {
        for (row, room) in self.ivars().state.borrow().rooms() {
            each(row, room);
        }
    }
}

/// The hunk a button stands for, from its tag.
fn tag(sender: Option<&AnyObject>) -> Option<usize> {
    sender
        .and_then(|s| s.downcast_ref::<NSControl>())
        .and_then(|c| usize::try_from(c.tag()).ok())
}

/// The rows of a diff tab's table: each hunk's header, a floating group row, followed by its lines.
pub(crate) fn line_rows() -> TableRows<DiffTab> {
    TableRows::new(
        |tab: &DiffTab, _| tab.ivars().state.borrow().rows.len(),
        |tab, _, column, row| tab.line_cell(column, row),
    )
    .group_rows(|tab, _, row| matches!(tab.row(row.cast_signed()), Some(Row::Hunk(_))))
    .heights(|tab, _, row| {
        let Some(lines) = tab.lines() else { return 18.0 };
        match tab.row(row.cast_signed()) {
            Some(Row::Hunk(_)) => scaled(diff_view::HUNK_HEIGHT),
            Some(Row::Pair(_, pair)) => lines.pair_height(pair.room()),
            _ => lines.line_height(),
        }
    })
    .row_views(|tab, _, row| tab.row_view(row))
    .on_row_added(|tab, view, row| tab.tint_row(view, row.cast_signed()))
}
