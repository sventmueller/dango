//! The file list of a workspace: the folder tree in a scroll view at the width of its place, and the buttons of its
//! title row.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_project::{TreeOptions, WatchEvent, Watcher};
use ide_ui_common::panel::source_list_outline;
use ide_ui_common::util::{main_soon, pin_inset, set_action};
use ide_ui_common::workspace_host::{AsWorkspace, Workspace};
use ide_ui_common::{style, ui_size};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, sel};
use objc2_app_kit::{NSOutlineView, NSView};
use objc2_foundation::NSEdgeInsets;
use splat_i18n::t;

use crate::folder::{Folder, Follower, Listing};
use crate::host::State;
use crate::view::{FileTreeSource, Pending};

#[cfg(feature = "selftest")]
mod selftest_probe;

/// The file list of a workspace, with what feeds it.
#[derive(Clone)]
pub struct FileTree(pub(crate) Retained<FileTreeSource>);

impl FileTree {
    /// The tree in its scroll view, the files page.
    pub fn page(&self) -> Retained<NSView> {
        self.0.ivars().page.clone()
    }

    /// The buttons of the panel's title row.
    pub fn buttons(&self) -> Retained<NSView> {
        let mut buttons = self.0.ivars().buttons.borrow_mut();
        buttons
            .get_or_insert_with(|| Retained::into_super(crate::header::buttons(&self.0)))
            .clone()
    }

    pub fn outline(&self) -> Option<Retained<NSOutlineView>> {
        self.0.outline()
    }

    /// Shows the entries the tree read of the folders in `listings`, those the view shows or waits for.
    pub fn listed(&self, listings: &[Listing]) {
        let Some(view) = self.0.outline() else { return };
        for (dir, entries) in listings {
            self.0.listed(&view, dir, entries.as_ref());
        }
        self.0.forget_rows();
    }
}

/// Builds the list of `workspace` over `folder` in place of the one it has; the folder's readings reach it through
/// [`FileTree::listed`].
pub fn attach(state: &State, workspace: &(impl AsWorkspace + ?Sized), folder: Rc<Folder>) -> FileTree {
    let workspace = workspace.as_workspace();
    state.panels.detach(workspace);
    build(state, workspace, state.panels.next_id(), folder)
}

/// The list of `workspace`, built for its base path with a watcher of its own the first time; `None` once the
/// workspace closed or its folder cannot be read.
pub(crate) fn attach_watching(state: &State, workspace: Workspace) -> Option<FileTree> {
    if let Some(panel) = state.panels.of(workspace) {
        return Some(FileTree(panel));
    }
    let root = workspace.project_root()?;
    let options = TreeOptions {
        show_ignored: crate::host::host().show_ignored(),
    };
    let id = state.panels.next_id();
    let show = move |listings: &[Listing]| {
        if let Some(panel) = crate::host::state().panels.get(id) {
            FileTree(panel).listed(listings);
        }
    };
    let folder = Folder::open(&root, options, move |_, listings| show(listings), watch_narrowly(show))
        .inspect_err(|error| ide_core::diag::report("reading a workspace's folder", error))
        .ok()?;
    Some(build(state, workspace, id, Rc::new(folder)))
}

/// The watcher of a list that shares its folder with no other part of the app: it refuses `/` and the home folder
/// itself, `show` gets the folders that changed, and the host hears of changed folders and repositories.
pub fn watch_narrowly(
    show: impl Fn(&[Listing]) + Clone + Send + 'static,
) -> impl FnOnce(&Path, Follower) -> std::io::Result<Watcher> {
    move |root, follower| {
        let watched = root.to_path_buf();
        Watcher::start_narrow(root, move |event| changed(&follower, &watched, &show, &event))
    }
}

fn changed(
    follower: &Follower,
    root: &Path,
    show: &(impl Fn(&[Listing]) + Clone + Send + 'static),
    event: &WatchEvent,
) {
    let show = show.clone();
    follower.apply(event, move |listings| {
        let dirs: Vec<PathBuf> = listings.iter().map(|(dir, _)| dir.clone()).collect();
        crate::host::host().files_changed(&dirs);
        show(listings);
    });
    if !follower.concerns_git(event) {
        return;
    }
    let git = git_may_have_changed(event);
    let only_files = match event {
        WatchEvent::Changed(changes) => changes.only_files(),
        WatchEvent::Rescan(_) => None,
    };
    let root = root.to_path_buf();
    main_soon(move || {
        let host = crate::host::host();
        if git {
            host.git_changed(&root);
        }
        match &only_files {
            Some(paths) => host.paths_changed(&root, paths),
            None => host.changed(&root),
        }
    });
}

/// Whether the repository may have changed with `event`: a rescan cannot tell.
fn git_may_have_changed(event: &WatchEvent) -> bool {
    match event {
        WatchEvent::Changed(changes) => changes.git_changed,
        WatchEvent::Rescan(_) => true,
    }
}

/// Lets go of the file list of `workspace`, as when it closes or the workspace does, and with the last hold on its
/// folder stops the watcher.
pub fn detach(state: &State, workspace: &(impl AsWorkspace + ?Sized)) {
    state.panels.detach(workspace.as_workspace());
}

/// The file list of `workspace`, if it is built.
pub fn of(state: &State, workspace: &(impl AsWorkspace + ?Sized)) -> Option<FileTree> {
    state.panels.of(workspace.as_workspace()).map(FileTree)
}

/// The user changed whether ignored and hidden files show: every list reads its open folders again.
pub fn show_ignored_changed(state: &State) {
    let show_ignored = crate::host::host().show_ignored();
    for panel in state.panels.live() {
        panel.ivars().folder.set_options(TreeOptions { show_ignored });
    }
}

/// Runs `f` with the list `id`, if it is still open.
pub(crate) fn with(id: u64, f: impl FnOnce(&FileTreeSource)) {
    crate::host::state().panels.with(id, f);
}

/// The list `id` of `workspace` over `folder`, with its tree view in a scroll view on the page.
fn build(state: &State, workspace: Workspace, id: u64, folder: Rc<Folder>) -> FileTree {
    let mtm = workspace.mtm();
    let view: Retained<NSOutlineView> = Retained::into_super(ide_ui_common::file_outline::FileOutline::new(
        mtm,
        ide_ui_common::panel::LIST_FRAME,
    ));
    let scroll = source_list_outline(mtm, &view, "name", t("Dateien"));
    let page = page(mtm, &scroll, crate::host::host().style().outdent);
    let hover = crate::hover::TreeHover::new(mtm, &view);
    let source = FileTreeSource::new(mtm, id, workspace.id(), folder, page, Weak::from(&*view), hover);
    view.setUsesAutomaticRowHeights(false);
    view.setAllowsMultipleSelection(true);
    ui_size::follow_rows(&view, style::ROW_HEIGHT);
    ide_ui_common::util::set_outline_source(&view, &*source);
    set_action(&view, &source, sel!(ideRowClicked:));
    ide_ui_common::util::set_double_action(&view, &source, sel!(ideRowDoubleClicked:));
    ide_ui_common::util::context_menu(mtm, &view, &*source);
    // `Folder::open` started reading the root.
    let root = source.ivars().folder.root().to_path_buf();
    let waiting = Pending {
        spinner: None,
        deep: false,
    };
    source.ivars().pending.borrow_mut().insert(root.clone(), waiting);
    source.spin_later(root);
    state.panels.insert(id, source.clone());
    FileTree(source)
}

/// The page of the tree in `scroll`, which reaches `outdent` past the page's leading edge, as the source list indents
/// its rows more than the other panels indent theirs.
fn page(mtm: MainThreadMarker, scroll: &Retained<objc2_app_kit::NSScrollView>, outdent: f64) -> Retained<NSView> {
    if outdent <= 0.0 {
        return Retained::into_super(scroll.clone());
    }
    let page = NSView::new(mtm);
    page.addSubview(scroll);
    pin_inset(
        scroll,
        &page,
        NSEdgeInsets {
            top: 0.0,
            left: -outdent,
            bottom: 0.0,
            right: 0.0,
        },
    );
    page
}

#[cfg(test)]
mod tests {
    use ide_project::{Changes, RescanReason};

    use super::*;

    #[test]
    fn a_change_tells_whether_the_repository_changed() {
        let mut changes = Changes::default();
        changes.dirs.insert(PathBuf::from("/p/src"));
        assert!(!git_may_have_changed(&WatchEvent::Changed(changes.clone())));
        changes.git_changed = true;
        assert!(git_may_have_changed(&WatchEvent::Changed(changes)));
    }

    #[test]
    fn after_missed_events_the_repository_may_have_changed_too() {
        for reason in [
            RescanReason::Dropped,
            RescanReason::Overflow,
            RescanReason::Failed("gone".into()),
        ] {
            assert!(git_may_have_changed(&WatchEvent::Rescan(reason)));
        }
    }
}
