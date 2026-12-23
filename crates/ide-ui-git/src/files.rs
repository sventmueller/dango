//! Opening files of a repository in the workspace's editor.

use std::path::PathBuf;

use ide_ui_common::workspace_host::{Files, Workspace};

/// Opens those of `files` in `workspace` that are still there.
pub(crate) fn open_there(workspace: Workspace, files: Vec<PathBuf>) {
    if files.is_empty() {
        return;
    }
    let window = workspace.id();
    ide_ui_common::disk::asked(
        &ide_core::lane::READS,
        "looking for the files to open",
        move || files.into_iter().filter(|file| file.is_file()).collect(),
        move |there: Vec<PathBuf>| {
            let Some(workspace) = Workspace::open(window) else {
                return;
            };
            for file in there {
                workspace.open_file(&file);
            }
        },
    );
}
