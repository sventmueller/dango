//! The Go build tags a project sets in its settings file (`keys::GO_BUILD_TAGS`), with which its gopls reads Go
//! files: given when gopls starts, and again when the file changes. Never for a remote workspace's copy, which is not
//! trusted (E22).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use crate::keys;
use dispatch2::MainThreadBound;
use ide_core::settings::Settings;
use ide_lsp::Language;
use ide_ui_common::util::main_soon;
use objc2::MainThreadMarker;

use crate::held::servers::{State, Workspace};
use crate::host;

/// The build tags the project at `folder` sets, as written; reads its settings file.
pub(crate) fn of(folder: &Path) -> String {
    Settings::load_user().in_project(folder).get(&keys::GO_BUILD_TAGS)
}

/// The watcher of `workspace`, the window of `folder`, saw `files` change: when the project's settings file is among
/// them, its running gopls servers get the build tags it sets now, read off the main thread.
pub(crate) fn files_changed(
    workspace: &Rc<Workspace>,
    folder: &Path,
    files: &Arc<BTreeMap<PathBuf, ide_project::FileChange>>,
) {
    if !files.contains_key(&Settings::project_file(folder)) || host::copy_of(folder).is_some() {
        return;
    }
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let workspace = MainThreadBound::new(Rc::downgrade(workspace), mtm);
    let folder = folder.to_path_buf();
    let read = ide_core::thread::detach("reading the Go build tags", move || {
        let tags = of(&folder);
        main_soon(move || {
            if let Some(mtm) = MainThreadMarker::new()
                && let Some(workspace) = workspace.get(mtm).upgrade()
            {
                apply(&workspace, &tags);
            }
        });
    });
    if let Err(unstarted) = read {
        ide_ui_common::diag::report("reading the Go build tags", unstarted.error);
    }
}

/// Tells each running gopls of `workspace` about the build tags `tags`, unless it has them already.
fn apply(workspace: &Workspace, tags: &str) {
    for slot in workspace.slots.borrow().iter() {
        if slot.language != Language::Go {
            continue;
        }
        let State::Running(server) = &*slot.state.borrow() else {
            continue;
        };
        let Some(settings) = ide_lsp::with_go_build_tags(&server.settings(), tags) else {
            continue;
        };
        match server.did_change_configuration(settings) {
            Ok(()) | Err(ide_lsp::Error::NotRunning | ide_lsp::Error::ServerGone) => {}
            Err(error) => ide_ui_common::diag::report("telling gopls about the Go build tags", error),
        }
    }
}
