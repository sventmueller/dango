//! What the self-test reads from and does with the history of a file (E567) and the menu of a commit (E570).

use std::path::Path;

use ide_git::CommitId;
use objc2::rc::Retained;
use objc2::{DefinedClass, sel};
use objc2_app_kit::NSTableCellView;
use objc2_foundation::NSIndexSet;

use super::DiffLine;
use crate::history_tab::HistoryTab;
use crate::host;
use crate::model::{RowKey, Section};
use ide_ui_common::workspace_host::{AsWorkspace, Workspace};

/// The tab with the history of a file as its list and the diff beside it show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileHistorySeen {
    /// The first line of each row: the commits' subjects, then the row that reads more if there is one.
    pub rows: Vec<String>,
    /// The selected row.
    pub chosen: Option<usize>,
    /// The lines of the diff in one column.
    pub lines: Vec<DiffLine>,
}

/// Chooses "Verlauf der Datei" in the context menu of the changed file `path`'s row, as a click on it does.
pub fn show_file_history(controller: &(impl AsWorkspace + ?Sized), path: &Path) {
    let key = RowKey::File(Section::Changes, path.to_path_buf());
    super::panel::menu_action(&controller.as_workspace(), key, sel!(ideGitFileHistory:));
}

/// What the tab with the history of `path`, relative to its repository, shows; `None` while there is no such tab.
pub fn file_history(controller: &(impl AsWorkspace + ?Sized), path: &Path) -> Option<FileHistorySeen> {
    let tab = find(&controller.as_workspace(), path)?;
    let table = &tab.ui().table;
    let rows = (0..table.numberOfRows()).filter_map(|row| {
        let cell = table.viewAtColumn_row_makeIfNecessary(0, row, true)?;
        let cell = cell.downcast::<NSTableCellView>().ok()?;
        // SAFETY: Reading the label the cell keeps as a subview, on the main thread.
        Some(unsafe { cell.textField() }?.stringValue().to_string())
    });
    Some(FileHistorySeen {
        rows: rows.collect(),
        chosen: usize::try_from(table.selectedRow()).ok(),
        lines: tab.ivars().diff.get().map_or_else(Vec::new, |diff| diff.shown_lines()),
    })
}

/// Selects the row `row` of the history of `path`, as a click on it does.
pub fn choose_version(controller: &(impl AsWorkspace + ?Sized), path: &Path, row: usize) {
    if let Some(tab) = find(&controller.as_workspace(), path) {
        let row = NSIndexSet::indexSetWithIndex(row);
        tab.ui().table.selectRowIndexes_byExtendingSelection(&row, false);
    }
}

fn find(controller: &Workspace, path: &Path) -> Option<Retained<HistoryTab>> {
    host::host().state().shared.history_tabs.live().into_iter().find(|tab| {
        let ivars = tab.ivars();
        ivars.controller == *controller && ivars.file.ends_with(path)
    })
}

/// The hash of the first commit titled `subject` in the graph.
pub fn commit_named(controller: &(impl AsWorkspace + ?Sized), subject: &str) -> Option<CommitId> {
    super::panel::commit_hash(&controller.as_workspace(), subject)
}

/// Whether the graph shows the tag `name` at one of its commits.
pub fn shows_tag(controller: &(impl AsWorkspace + ?Sized), name: &str) -> bool {
    let tag = format!("tag: {name}");
    host::of(&controller.as_workspace()).is_some_and(|panel| {
        let state = panel.read();
        state.model.commits.iter().any(|commit| commit.refs.contains(&tag))
    })
}
