//! The file list of a workspace: the folder tree in a scroll view at the width of its place, and the buttons of its
//! title row.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ide_core::lane::{Answer, Lane};
use ide_project::{TreeOptions, WatchEvent, Watcher};
use ide_ui_common::panel::source_list_outline;
use ide_ui_common::source::OutlineSource;
use ide_ui_common::util::{main_soon, pin_inset, set_action};
use ide_ui_common::workspace_host::{AsWorkspace, Workspace, WorkspaceId};
use ide_ui_common::{build, style, ui_size};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, Message, sel};
use objc2_app_kit::{NSOutlineView, NSView};
use splat_i18n::t;

use crate::folder::{Folder, Follower, Listing};
use crate::host::EventsHost;
use crate::view::{FileTreeSource, Pending, State, Way};

#[cfg(feature = "selftest")]
mod selftest_probe;

/// The threads that open the folders of lists: one on a volume that hangs holds its thread for good.
static OPENING: Lane = Lane::with_start("ide-file-lists", 8, 64, ide_core::priority::user_initiated);

/// How long a list waits for its folder before its place shows without it.
const PATIENCE: Duration = Duration::from_millis(100);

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

/// Builds the list of `workspace` over `folder` in place of the one it has and has the folder read its root; what it
/// reads reaches the list through [`FileTree::listed`].
pub fn attach(state: &Rc<State>, workspace: &(impl AsWorkspace + ?Sized), folder: Rc<Folder>) -> FileTree {
    let workspace = workspace.as_workspace();
    let_go(state, workspace);
    build(state, workspace, way(state, workspace), folder)
}

/// The way back to a new list of `workspace`.
fn way(state: &Rc<State>, workspace: Workspace) -> Way {
    Way {
        lists: state.home.back(state, workspace.mtm()),
        id: state.panels.next_id(),
    }
}

/// The list of `workspace`, built for its base path with a watcher of its own the first time; `None` once the
/// workspace closed or its folder cannot be read, and until the disk opened it, which `events` then hears.
pub(crate) fn attach_watching(
    state: &Rc<State>,
    workspace: Workspace,
    events: &'static dyn EventsHost,
) -> Option<FileTree> {
    if let Some(panel) = state.panels.of(workspace) {
        return Some(FileTree(panel));
    }
    if state.opening.borrow().contains_key(&workspace.id()) {
        return None;
    }
    let root = workspace.project_root()?;
    let options = TreeOptions {
        show_ignored: crate::host::style_host().show_ignored(),
    };
    let way = way(state, workspace);
    let shown = way.clone();
    let show = move |listings: &[Listing]| {
        shown.with(|panel| FileTree(panel.retain()).listed(listings));
    };
    let opening = OPENING.ask_within(state.patience.unwrap_or(PATIENCE), move || {
        let listed = show.clone();
        Folder::open(
            &root,
            options,
            move |_, listings| listed(listings),
            watch_narrowly(events, show),
        )
    });
    match opening {
        Ok(Answer::Now(opened)) => Some(build(state, workspace, way, Rc::new(readable(opened)?))),
        Ok(Answer::Later(pending)) => {
            let workspace = workspace.id();
            state.opening.borrow_mut().insert(workspace, way.id);
            pending.then(move |opened| main_soon(move || came_late(workspace, &way, opened, events)));
            None
        }
        Err(refused) => {
            ide_core::diag::report("reading a workspace's folder", format!("{refused:?}"));
            None
        }
    }
}

/// The folder a worker `opened`, unless it cannot be read, which the log then says.
fn readable(opened: Option<std::io::Result<Folder>>) -> Option<Folder> {
    opened?
        .inspect_err(|error| ide_core::diag::report("reading a workspace's folder", error))
        .ok()
}

/// Builds the list at the end of `way` over the folder a worker `opened` after its place showed without it, unless the
/// list was let go or `workspace` closed meanwhile.
fn came_late(
    workspace: WorkspaceId,
    way: &Way,
    opened: Option<std::io::Result<Folder>>,
    events: &'static dyn EventsHost,
) {
    let built = way.lists.with(|state| {
        let awaited = state.opening.borrow().get(&workspace) == Some(&way.id);
        if !awaited {
            return false;
        }
        state.opening.borrow_mut().remove(&workspace);
        let still = Workspace::new(workspace);
        if still.project_root().is_none() {
            return false;
        }
        let Some(folder) = readable(opened) else { return false };
        build(state, still, way.clone(), Rc::new(folder));
        true
    });
    if built == Some(true) {
        events.list_ready(workspace);
    }
}

fn let_go(state: &State, workspace: Workspace) {
    state.opening.borrow_mut().remove(&workspace.id());
    state.panels.detach(workspace);
}

/// The watcher of a list that shares its folder with no other part of the app: it refuses `/` and the home folder
/// itself, `show` gets the folders that changed, and `events` hears of changed folders and repositories.
pub fn watch_narrowly(
    events: &'static dyn EventsHost,
    show: impl Fn(&[Listing]) + Clone + Send + 'static,
) -> impl FnOnce(&Path, Follower) -> std::io::Result<Watcher> {
    move |root, follower| {
        let watched = root.to_path_buf();
        Watcher::start_narrow(root, move |event| {
            changed(&follower, &watched, events, &show, &event);
        })
    }
}

fn changed(
    follower: &Follower,
    root: &Path,
    events: &'static dyn EventsHost,
    show: &(impl Fn(&[Listing]) + Clone + Send + 'static),
    event: &WatchEvent,
) {
    let show = show.clone();
    follower.apply(event, move |listings| {
        let dirs: Vec<PathBuf> = listings.iter().map(|(dir, _)| dir.clone()).collect();
        events.files_changed(&dirs);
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
        if git {
            events.git_changed(&root);
        }
        match &only_files {
            Some(paths) => events.paths_changed(&root, paths),
            None => events.changed(&root),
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
    let_go(state, workspace.as_workspace());
}

/// The file list of `workspace`, if it is built.
pub fn of(state: &State, workspace: &(impl AsWorkspace + ?Sized)) -> Option<FileTree> {
    state.panels.of(workspace.as_workspace()).map(FileTree)
}

/// The user changed whether ignored and hidden files show: every list reads its open folders again.
pub fn show_ignored_changed(state: &State) {
    let show_ignored = crate::host::style_host().show_ignored();
    for panel in state.panels.live() {
        panel.ivars().folder.set_options(TreeOptions { show_ignored });
    }
}

/// The list of `workspace` at the end of `way` over `folder`, with its tree view in a scroll view on the page.
fn build(state: &State, workspace: Workspace, way: Way, folder: Rc<Folder>) -> FileTree {
    let (mtm, id) = (workspace.mtm(), way.id);
    let view: Retained<NSOutlineView> = Retained::into_super(ide_ui_common::file_outline::FileOutline::new(
        mtm,
        ide_ui_common::panel::LIST_FRAME,
    ));
    let scroll = source_list_outline(mtm, &view, "name", t("Dateien"));
    let page = page(mtm, &scroll, crate::host::style_host().style().outdent);
    let hover = crate::hover::TreeHover::new(mtm, &view);
    let remote = crate::host::disk_host().store(folder.root()).is_some();
    let source = FileTreeSource::new(mtm, way, workspace.id(), folder, page, Weak::from(&*view), hover);
    source.ivars().model.borrow_mut().set_remote(remote);
    view.setUsesAutomaticRowHeights(false);
    view.setAllowsMultipleSelection(true);
    ui_size::follow_rows(&view, style::ROW_HEIGHT);
    OutlineSource::attach(&view, &*source, ide_ui_common::panel::tree_rows::<FileTreeSource>());
    set_action(&view, &source, sel!(ideRowClicked:));
    ide_ui_common::util::set_double_action(&view, &source, sel!(ideRowDoubleClicked:));
    ide_ui_common::util::context_menu(mtm, &view, &*source);
    let root = source.ivars().folder.root().to_path_buf();
    source
        .ivars()
        .pending
        .borrow_mut()
        .insert(root.clone(), Pending::default());
    source.spin_later(root);
    state.panels.insert(id, source.clone());
    source.ivars().folder.expand(source.ivars().folder.root());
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
    pin_inset(scroll, &page, build::insets(0.0, -outdent, 0.0, 0.0));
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
