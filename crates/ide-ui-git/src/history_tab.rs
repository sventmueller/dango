//! The tab with the history of a file, as AppKit sees it: the list of the commits that changed it, their menu, and
//! beside them the diff of the chosen one; `file_history` opens the tabs, reads git and runs what the menu offers.

use std::cell::{OnceCell, RefCell};
use std::path::PathBuf;

use ide_git::CommitId;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly, define_class};
use objc2_app_kit::{NSMenu, NSMenuDelegate, NSMenuItem, NSView};
use objc2_foundation::{NSDateFormatter, NSObjectProtocol};

use super::diff_tab::DiffTab;
use ide_ui_common::source::TableRows;
use ide_ui_common::util::guarded;
use ide_ui_common::workspace_host::Workspace;
use model::State;
use view::Ui;

pub(crate) mod model;
pub(crate) mod view;

pub(crate) struct HistoryIvars {
    pub(crate) id: u64,
    pub(crate) controller: Workspace,
    /// The id of the workspace's Git panel, which runs what changes the repository and shows how that ended.
    pub(crate) panel: u64,
    /// The workspace's base path, whose Git panel says when git changed.
    pub(crate) window_root: PathBuf,
    /// Where git looks for the repository: its root, or the file itself where nothing knows it.
    pub(crate) from: PathBuf,
    pub(crate) file: PathBuf,
    /// The folders of which one has to hold the file once links are resolved; none where git named the file.
    pub(crate) trusted: Vec<PathBuf>,
    /// The commit the history begins at while the current branch lacks it.
    pub(crate) start: Option<CommitId>,
    pub(crate) state: RefCell<State>,
    pub(crate) ui: OnceCell<Ui>,
    pub(crate) diff: OnceCell<Retained<DiffTab>>,
    /// Writes the times of the commits in their tooltips.
    pub(crate) dates: OnceCell<Retained<NSDateFormatter>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `HistoryTab` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEGitHistoryTab"]
    #[ivars = HistoryIvars]
    pub(crate) struct HistoryTab;

    unsafe impl NSObjectProtocol for HistoryTab {}

    unsafe impl NSMenuDelegate for HistoryTab {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            guarded((), || self.fill_menu(menu));
        }
    }

    impl HistoryTab {
        #[unsafe(method(ideGitHistoryCommit:))]
        fn commit_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(item) = sender.and_then(|s| s.downcast_ref::<NSMenuItem>()) {
                    self.run_item(item);
                }
            });
        }
    }
);

/// The rows of the list: the commits, then the one that reads the next page.
pub(crate) fn rows() -> TableRows<HistoryTab> {
    TableRows::new(
        |tab: &HistoryTab, _| tab.ivars().state.borrow().versions.rows(),
        |tab, _, _, row| Some(tab.cell(row)),
    )
    .heights(|_, _, _| view::row_height())
    .row_views(|_, table, _| Some(ide_ui_common::panel::PanelRow::kept(table)))
    .on_selection(HistoryTab::selection_changed)
}
