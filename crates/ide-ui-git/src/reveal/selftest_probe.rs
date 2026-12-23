//! The self-test's hooks of `reveal.rs`.

use super::*;
use crate::host;

/// The hash of the commit selected in the Git panel of `controller`, for the self-test.
pub fn selected_commit(controller: &(impl AsWorkspace + ?Sized)) -> Option<CommitId> {
    let controller = &controller.as_workspace();
    let panel = host::of(controller)?;
    let outline = &panel.built_ui().outline;
    let item = outline.itemAtRow(outline.selectedRow())?;
    match crate::panel::key_of(&item)? {
        RowKey::Commit(hash) => Some(hash),
        _ => None,
    }
}
