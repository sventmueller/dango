//! What follows the changes on disk below the folder of a window: the editors, the language servers, Git, CI, the
//! debugger's configurations, the page previews and the window itself, told in this order on the main thread.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use ide_project::WatchEvent;
use ide_ui_files::Listing;

use crate::project::FollowsFolder;
use crate::util::main_soon;
use crate::window::{AppContext, Back};

pub(super) struct Folders(Back);

impl Folders {
    pub(super) fn of(back: Back) -> Arc<dyn FollowsFolder> {
        Arc::new(Folders(back))
    }

    /// Has the main thread run `work` with the app: a watcher reports on its own thread and knows no window.
    fn in_app(&self, work: impl FnOnce(&Rc<AppContext>) + Send + 'static) {
        let back = self.0.clone();
        main_soon(move || {
            back.with(work);
        });
    }

    /// Has the open editors of files in the folders `event` names look at their files, whether or not the tree has read
    /// those folders: an editor opened by quick open or a link sits in a folder the list never showed, and a checkout by
    /// another program changes it all the same.
    fn editors_follow(&self, root: &Path, event: &WatchEvent) {
        let (dirs, below): (Vec<PathBuf>, Vec<PathBuf>) = match event {
            WatchEvent::Changed(changes) => (
                changes.dirs.iter().cloned().collect(),
                changes.subtrees.iter().cloned().collect(),
            ),
            WatchEvent::Rescan(_) => (vec![], vec![root.to_path_buf()]),
        };
        if dirs.is_empty() && below.is_empty() {
            return;
        }
        self.in_app(move |cx| {
            crate::editor::files_changed(cx.editor(), &dirs);
            for dir in &below {
                crate::editor::check_disk_below(cx.editor(), dir);
            }
        });
    }
}

impl FollowsFolder for Folders {
    fn listed(&self, root: &Path, listings: &[Listing]) {
        crate::window::tree_listed(root, listings);
    }

    fn changed(&self, root: &Path, event: &WatchEvent, only_ignored: bool) {
        let root = root.to_path_buf();
        self.editors_follow(&root, event);
        if let WatchEvent::Changed(changes) = event
            && !changes.files.is_empty()
        {
            let (root, files) = (root.clone(), Arc::new(changes.files.clone()));
            self.in_app(move |cx| {
                ide_ui_lsp::files_changed(cx.lsp(), &root, &files);
                if let Some(mtm) = objc2::MainThreadMarker::new() {
                    let paths: Vec<std::path::PathBuf> = files.keys().cloned().collect();
                    crate::site_preview::files_changed(mtm, &root, &paths);
                }
            });
        }
        let launch = match event {
            WatchEvent::Changed(changes) => changes.files.contains_key(&root.join(".vscode/launch.json")),
            WatchEvent::Rescan(_) => true,
        };
        if !only_ignored || launch {
            let root = root.clone();
            let only_files = match event {
                WatchEvent::Changed(changes) => changes.only_files(),
                WatchEvent::Rescan(_) => None,
            };
            self.in_app(move |cx| {
                if !only_ignored {
                    match &only_files {
                        Some(files) => ide_ui_git::files_changed(cx.git(), &root, files),
                        None => ide_ui_git::changed(cx.git(), &root),
                    }
                    crate::ci_panel::changed(cx, &root);
                }
                if launch {
                    crate::debug::launch_changed(cx, &root);
                }
            });
        }
        let (git, files) = match event {
            WatchEvent::Changed(changes) => (
                changes.git_changed,
                !changes.dirs.is_empty() || !changes.subtrees.is_empty(),
            ),
            WatchEvent::Rescan(_) => (true, true),
        };
        if git {
            let root = root.clone();
            self.in_app(move |cx| crate::editor::git_changed(cx.editor(), &root));
        }
        if files {
            let root = root.clone();
            main_soon(move || crate::window::files_changed_on_disk(&root, only_ignored));
        }
        if let WatchEvent::Rescan(_) = event {
            let root = root.clone();
            self.in_app(move |cx| ide_ui_lsp::rescanned(cx.lsp(), &root));
        }
    }
}
