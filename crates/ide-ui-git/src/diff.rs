//! The diff tab: one file's staged or unstaged changes, read only, with buttons that stage, unstage or discard a single
//! hunk; or, without buttons, what a commit of the history or an entry of the stash changed in it. A single
//! click in the panel shows it in one preview tab that the next single click replaces, a double click keeps it.

use std::cell::{OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use ide_git::{Change, CommitId, DiffSource, FileCommit, FileDiff, Hunk};
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, msg_send};
use objc2_app_kit::NSView;
use splat_i18n::{t, tf};

use super::diff_tab::model;
#[cfg(feature = "worktrees")]
pub(crate) use super::diff_tab::model::since_key;
pub(crate) use super::diff_tab::model::{commit_key, key, stash_key};
use super::diff_tab::{DiffIvars, DiffTab, Fixed, HunkAction, Version, line_rows};
use super::diff_view::{self, Row, Ui};
use super::inline::{self, Inline};
use super::lines;
use super::sheets;
use super::text::{Problem, problem};
use super::work::{At, Source};
use super::{access, files};
use crate::State;
use ide_ui_common::reading::Ticket;
use ide_ui_common::registry::Handle;
use ide_ui_common::source::TableSource;
use ide_ui_common::workspace_host::{AsWorkspace, Tabs, Workspace};

/// The base path of `workspace` as the Git panel names it, its links resolved.
fn window_root(workspace: &Workspace) -> Option<PathBuf> {
    workspace
        .project_root()
        .map(|root| ide_ui_common::disk::real_path(&root))
}

/// Keeps the worktree diff tabs of `controller`'s window in step with `trees` as the Git panel read them: a tab whose
/// worktree is gone or whose file it no longer changes, as after taking its work over, closes; the others compare
/// against where the branch and the base meet now.
#[cfg(feature = "worktrees")]
pub(crate) fn follow_trees(
    state: &State,
    controller: &(impl AsWorkspace + ?Sized),
    trees: &[crate::worktrees::TreeState],
) {
    let controller = &controller.as_workspace();
    let mut gone = Vec::new();
    for tab in state.shared.diff_tabs.live() {
        let ivars = tab.ivars();
        let Some(Fixed::Since(base, _)) = &ivars.commit else {
            continue;
        };
        if ivars.controller != *controller {
            continue;
        }
        let tree = trees.iter().find(|t| t.tree.path == ivars.repo_root);
        match tree.filter(|t| t.changed.iter().any(|f| f.path == ivars.path)) {
            Some(tree) => base.borrow_mut().clone_from(&tree.since),
            None => gone.push(since_key(&ivars.repo_root, &ivars.path)),
        }
    }
    for key in gone {
        if let Some(id) = controller.tab_with_key(&key) {
            controller.close_tab(id);
        }
    }
}

/// Has the diffs of the tabs of the workspace whose base path is `window_root` follow a change in the repository.
pub(crate) fn refresh_for(state: &State, window_root: &Path) {
    for tab in state.shared.diff_tabs.live() {
        if tab.ivars().window_root == window_root {
            tab.refresh();
        }
    }
}

/// Shows the diff of `path`, relative to `repo_root`, in its tab, opening one if there is none; `preview` opens it
/// in the workspace's preview tab and leaves an open tab as it is, else an open preview tab is kept.
pub(crate) fn show(
    state: &State,
    controller: &(impl AsWorkspace + ?Sized),
    repo_root: &Path,
    path: &Path,
    staged: bool,
    preview: bool,
) {
    let controller = &controller.as_workspace();
    let key = key(path, staged);
    if select_open(controller, &key, preview) {
        return;
    }
    let Some(window_root) = window_root(controller) else {
        return;
    };
    let tab = DiffTab::new(
        state,
        controller,
        window_root,
        repo_root.to_path_buf(),
        path.to_path_buf(),
        staged,
        None,
    );
    let name = model::file_name(path);
    let title = if staged {
        tf("{} (vorgemerkt)", &[&name])
    } else {
        tf("{} (Änderungen)", &[&name])
    };
    place(controller, tab, key, &title, preview);
}

/// Shows what the thread `title` changed in `path` of its worktree at `tree` since `base`, like [`show`].
#[cfg(feature = "worktrees")]
pub(crate) fn show_since(
    state: &State,
    controller: &(impl AsWorkspace + ?Sized),
    tree: &Path,
    path: &Path,
    base: &CommitId,
    title: &str,
    preview: bool,
) {
    let controller = &controller.as_workspace();
    let key = since_key(tree, path);
    if select_open(controller, &key, preview) {
        return;
    }
    let Some(window_root) = window_root(controller) else {
        return;
    };
    let since = Fixed::Since(RefCell::new(base.clone()), title.to_string());
    let tab = DiffTab::new(
        state,
        controller,
        window_root,
        tree.to_path_buf(),
        path.to_path_buf(),
        false,
        Some(since),
    );
    let name = model::file_name(path);
    place(controller, tab, key, &tf("{} (Thread)", &[&name]), preview);
}

/// Shows what the commit `hash` changed in `path`, relative to `repo_root`, like [`show`].
pub(crate) fn show_commit(
    state: &State,
    controller: &(impl AsWorkspace + ?Sized),
    repo_root: &Path,
    hash: &CommitId,
    path: &Path,
    preview: bool,
) {
    let controller = &controller.as_workspace();
    let key = commit_key(hash, path);
    if select_open(controller, &key, preview) {
        return;
    }
    let Some(window_root) = window_root(controller) else {
        return;
    };
    let tab = DiffTab::new(
        state,
        controller,
        window_root,
        repo_root.to_path_buf(),
        path.to_path_buf(),
        false,
        Some(Fixed::Commit(hash.clone())),
    );
    let name = model::file_name(path);
    place(
        controller,
        tab,
        key,
        &tf("{} ({})", &[&name, &model::short(hash)]),
        preview,
    );
}

/// Shows what the stash entry `hash`, called `name`, changed in `path`, relative to `repo_root`, like [`show`].
pub(crate) fn show_stash(
    state: &State,
    controller: &(impl AsWorkspace + ?Sized),
    repo_root: &Path,
    hash: &CommitId,
    name: &str,
    path: &Path,
    preview: bool,
) {
    let controller = &controller.as_workspace();
    let key = stash_key(hash, path);
    if select_open(controller, &key, preview) {
        return;
    }
    let Some(window_root) = window_root(controller) else {
        return;
    };
    let tab = DiffTab::new(
        state,
        controller,
        window_root,
        repo_root.to_path_buf(),
        path.to_path_buf(),
        false,
        Some(Fixed::Stash(hash.clone(), name.to_string())),
    );
    let file = model::file_name(path);
    place(controller, tab, key, &tf("{} ({})", &[&file, name]), preview);
}

/// The diff of the version of `path`, relative to `repo_root`, that [`DiffTab::show_version`] names, for the tab with
/// the file's history.
pub(crate) fn of_versions(
    state: &State,
    controller: &Workspace,
    window_root: &Path,
    repo_root: &Path,
    path: &Path,
) -> Retained<DiffTab> {
    DiffTab::new(
        state,
        controller,
        window_root.to_path_buf(),
        repo_root.to_path_buf(),
        path.to_path_buf(),
        false,
        Some(Fixed::Version(RefCell::new(None))),
    )
}

fn place(controller: &Workspace, tab: Retained<DiffTab>, key: String, title: &str, preview: bool) {
    tab.reload();
    let kind = crate::host::style().diff_tab;
    if preview {
        let _ = controller.add_preview_tab(kind, Some(key), title, tab.into_super());
    } else {
        let _ = controller.add_tab(kind, Some(key), title, tab.into_super());
    }
}

/// The tab of `key` in `controller`, brought to the front and kept unless `preview`; whether there is one.
fn select_open(controller: &Workspace, key: &str, preview: bool) -> bool {
    let Some(tab) = controller.tab_with_key(key) else {
        return false;
    };
    if !preview {
        controller.keep_tab(tab);
    }
    controller.select_tab(key);
    true
}

impl DiffTab {
    fn new(
        state: &State,
        controller: &Workspace,
        window_root: PathBuf,
        repo_root: PathBuf,
        path: PathBuf,
        staged: bool,
        commit: Option<Fixed>,
    ) -> Retained<DiffTab> {
        let mtm: MainThreadMarker = controller.mtm();
        let tabs = &state.shared.diff_tabs;
        let (panels, root) = (Rc::downgrade(&state.panels), window_root.clone());
        let refresh_panels = move || {
            for panel in panels.upgrade().iter().flat_map(|panels| panels.for_root(&root)) {
                panel.start_refresh();
            }
        };
        let ivars = DiffIvars {
            handle: Handle::new(tabs, tabs.next_id(), mtm),
            controller: *controller,
            refresh_panels: Box::new(refresh_panels),
            window_root,
            repo_root,
            path,
            staged,
            commit,
            ui: OnceCell::new(),
            state: RefCell::default(),
            watches: OnceCell::new(),
        };
        let frame = ide_ui_common::style::START_FRAME;
        // SAFETY: NSView's designated initializer, called once on the newly allocated object.
        let tab: Retained<DiffTab> =
            unsafe { msg_send![super(DiffTab::alloc(mtm).set_ivars(ivars)), initWithFrame: frame] };
        let ivars = tab.ivars();
        let side = match &ivars.commit {
            Some(Fixed::Commit(hash)) => tf("Commit {}", &[&model::short(hash)]),
            Some(Fixed::Stash(_, name)) => tf("Stash {}", &[name]),
            #[cfg(feature = "worktrees")]
            Some(Fixed::Since(_, title)) => tf("Was der Thread „{}“ geändert hat", &[title]),
            Some(Fixed::Version(_)) => String::new(),
            None if ivars.staged => t("Vorgemerkte Änderungen").to_string(),
            None => t("Nicht vorgemerkte Änderungen").to_string(),
        };
        let ui = Ui::new(mtm, &tab, &ivars.path, &side, crate::host::diff_font_size());
        TableSource::attach(&ui.lines.table, &*tab, line_rows());
        let _ = ivars.ui.set(ui);
        let _ = ivars.watches.set(lines::watch(mtm, &tab, crate::host::diff_font_size));
        tabs.insert(ivars.handle.id(), Weak::from(&*tab));
        let weak = Weak::from(&*tab);
        let came = move || {
            if let Some(tab) = weak.load() {
                tab.catch_up();
            }
        };
        ide_ui_common::panel::watch_view(&tab, came, None);
        tab
    }

    /// How git may treat the repository, as the workspace's trust says now, and where it runs.
    fn at(&self) -> At {
        let root = &self.ivars().repo_root;
        access::at(access::policy_of(&self.ivars().controller, root), root)
    }

    pub(crate) fn open_file(&self) {
        let full = self.ivars().repo_root.join(&self.ivars().path);
        files::open_there(self.ivars().controller, vec![full]);
    }

    /// Opens the file in the editor to resolve its conflicts, if it is still there.
    pub(crate) fn resolve_conflicts(&self) {
        let full = self.ivars().repo_root.join(&self.ivars().path);
        let window = self.ivars().controller.id();
        ide_ui_common::disk::asked(
            &ide_core::lane::READS,
            "looking for a file with conflicts",
            move || full.is_file().then_some(full),
            move |there| {
                if let Some(file) = there {
                    crate::host::host().resolve_conflicts(window, &file);
                }
            },
        );
    }

    /// Shows what `version`, a commit of the file's history, did to the file; until its diff is read, the header and the
    /// lines stay those of the one before.
    pub(crate) fn show_version(&self, version: &FileCommit) {
        let Some(Fixed::Version(shown)) = &self.ivars().commit else {
            return;
        };
        let hash = &version.commit.hash;
        let next = Version {
            commit: hash.clone(),
            file: version.file.clone(),
        };
        let (failed, wants_read) = {
            let state = self.ivars().state.borrow();
            (state.has_failed(), state.wants_read())
        };
        if !failed {
            self.ui().show_message(None);
        }
        if shown.borrow().as_ref() == Some(&next) && !wants_read {
            return;
        }
        shown.replace(Some(next));
        self.reload();
    }

    /// The version chosen in the file's history.
    fn version(&self) -> Option<Version> {
        match &self.ivars().commit {
            Some(Fixed::Version(shown)) => shown.borrow().clone(),
            _ => None,
        }
    }

    /// Has the header name the chosen version, whose diff or failure shows from now on.
    fn show_version_side(&self) {
        if let Some(Version { commit, file }) = self.version() {
            let side = model::version_side(&commit, &file, &self.ivars().path);
            self.ui().show_side(&side);
        }
    }

    /// Whether the diff is of the version chosen in the file's history.
    fn is_version(&self) -> bool {
        matches!(self.ivars().commit, Some(Fixed::Version(_)))
    }

    /// The repository changed: a diff that can have changed with it is read again, out of view once it shows.
    fn refresh(&self) {
        let ivars = self.ivars();
        let source = self.at().source(&ivars.repo_root);
        let settled = matches!(
            &ivars.commit,
            Some(Fixed::Commit(_) | Fixed::Stash(..) | Fixed::Version(_))
        );
        // A window behind others in its tab group counts as in view, as no view hears of its coming to the front.
        let shows = !ide_ui_common::panel::out_of_view(self);
        let asked = self.version();
        if ivars
            .state
            .borrow_mut()
            .changed(settled, asked.as_ref(), &source, shows)
        {
            self.reload();
        }
    }

    /// The tab came into view: a change it missed meanwhile is read.
    fn catch_up(&self) {
        if self.ivars().state.borrow().is_stale() {
            self.reload();
        }
    }

    /// Reads the diff again, or once more after the read that runs; nothing before a version is chosen.
    pub(crate) fn reload(&self) {
        let ivars = self.ivars();
        if matches!(&ivars.commit, Some(Fixed::Version(shown)) if shown.borrow().is_none()) {
            return;
        }
        let at = self.at();
        let source = at.source(&ivars.repo_root);
        let Some(ticket) = ivars.state.borrow_mut().begin_load(source) else {
            return;
        };
        let (root, path, staged) = (ivars.repo_root.clone(), ivars.path.clone(), ivars.staged);
        let handle = ivars.handle.clone();
        let commit = ivars.commit.clone();
        let queued = access::local(
            &ivars.repo_root,
            move || {
                let diff = match commit {
                    Some(Fixed::Commit(hash)) => load_commit(&root, &at, &path, &hash),
                    Some(Fixed::Stash(hash, _)) => load_stash(&root, &at, &path, &hash),
                    #[cfg(feature = "worktrees")]
                    Some(Fixed::Since(base, _)) => load_since(&root, &at, &path, &base.into_inner()),
                    Some(Fixed::Version(shown)) => load_version(&root, &at, shown.into_inner()),
                    None => load(&root, &at, &path, staged),
                }?;
                let deadline = Instant::now() + inline::BUDGET;
                let marks = diff.as_ref().map(|diff| Inline::of(diff, deadline)).unwrap_or_default();
                Ok((diff, marks))
            },
            move |result| handle.with(|tab| tab.loaded(&ticket, result)),
        );
        if !queued {
            self.ivars().state.borrow_mut().load_not_queued();
            self.show_failure(t("Git ist gerade ausgelastet. Versuch es gleich noch einmal."));
        }
    }

    /// Says why git gave no diff; the lines of another version go.
    fn show_failure(&self, message: &str) {
        let emptied = self.ivars().state.borrow_mut().missed(self.version());
        let ui = self.ui();
        self.show_version_side();
        if emptied {
            ui.show_notice(None);
            ui.lines.reload();
        }
        ui.show_message(Some(message));
    }

    fn loaded(&self, ticket: &Ticket<Source>, result: Option<Result<(Option<FileDiff>, Inline), Problem>>) {
        let now = self.at().source(&self.ivars().repo_root);
        let ended = self.ivars().state.borrow_mut().end_load(ticket, now);
        let Some(again) = ended else {
            let superseded = self.ivars().state.borrow().is_loading();
            if !superseded {
                self.reload();
            }
            return;
        };
        match result {
            // Another version may be chosen by now, whose read follows.
            _ if again && self.is_version() => {}
            Some(Ok((diff, marks))) => {
                let recovered = self.ivars().state.borrow_mut().arrived(self.version());
                if recovered {
                    self.ui().show_message(None);
                }
                self.show_version_side();
                self.show_diff(diff, marks);
            }
            Some(Err(problem)) => self.show_failure(&problem.message),
            None => self.show_failure(t("Git ist unerwartet abgebrochen.")),
        }
        if again {
            self.reload();
        }
    }

    fn show_diff(&self, diff: Option<FileDiff>, marks: Inline) {
        if !self.ivars().state.borrow_mut().show(diff, marks) {
            return;
        }
        let state = self.ivars().state.borrow();
        let ui = self.ui();
        let resolvable = self.resolvable(state.diff.as_ref());
        ui.show_notice(if resolvable {
            Some(t("Die Datei hat Konflikte."))
        } else if self.is_version() && state.diff.is_none() {
            Some(t("Dieser Commit hat die Datei nicht geändert."))
        } else {
            diff_view::notice(state.diff.as_ref(), self.ivars().staged)
        });
        ui.show_resolve(resolvable);
        ui.fit_text_column(state.diff.as_ref());
        drop(state);
        ui.lines.reload();
        if self.is_version() {
            ui.lines.table.scrollRowToVisible(0);
        }
    }

    /// Whether the conflicts of `diff` can be resolved in the editor: a file of the working tree with conflicts, in a
    /// trusted workspace on this Mac; a remote workspace keeps the hint to open the file.
    fn resolvable(&self, diff: Option<&FileDiff>) -> bool {
        let at = self.at();
        diff.is_some_and(|diff| diff.change == Change::Unmerged)
            && self.ivars().commit.is_none()
            && at.policy == ide_git::Policy::Trusted
            && !at.place.is_remote()
    }

    /// The hunk whose header holds the button `sender`; `None` for one whose row was replaced while it was pressed.
    fn hunk_of(&self, sender: Option<&AnyObject>) -> Option<usize> {
        let button = sender?.downcast_ref::<NSView>()?;
        match self
            .ivars()
            .state
            .borrow()
            .row(self.ui().lines.table.rowForView(button))
        {
            Some(Row::Hunk(index)) => Some(index),
            _ => None,
        }
    }

    pub(crate) fn hunk_action(&self, action: HunkAction, sender: Option<&AnyObject>) {
        let Some(index) = self.hunk_of(sender) else { return };
        if action != HunkAction::Discard {
            self.run_hunk(action, index);
            return;
        }
        let asked = {
            let state = self.ivars().state.borrow();
            state.diff.as_ref().and_then(|diff| diff.hunks.get(index).cloned())
        };
        let (Some(asked), Some(window)) = (asked, self.window()) else {
            return;
        };
        let handle = self.ivars().handle.clone();
        sheets::confirm(
            &window,
            t("Abschnitt verwerfen?"),
            t("Die Änderungen dieses Abschnitts gehen verloren. Das lässt sich nicht widerrufen."),
            t("Verwerfen"),
            move || handle.with(|tab| tab.discard_hunk(&asked)),
        );
    }

    /// Discards the hunk `asked`, which the user confirmed, unless it changed since.
    fn discard_hunk(&self, asked: &Hunk) {
        let begun = self.ivars().state.borrow_mut().begin_discard(asked);
        match begun {
            Some((diff, index)) => self.change_hunk(HunkAction::Discard, diff, index),
            None => self.ui().show_message(Some(t(
                "Der Abschnitt wurde nicht verworfen, weil sich die Datei inzwischen geändert hat.",
            ))),
        }
    }

    /// Stages, unstages or discards the hunk at `index` of the diff on view.
    pub(crate) fn run_hunk(&self, action: HunkAction, index: usize) {
        let diff = self.ivars().state.borrow_mut().begin_hunk();
        if let Some(diff) = diff {
            self.change_hunk(action, diff, index);
        }
    }

    fn change_hunk(&self, action: HunkAction, diff: FileDiff, index: usize) {
        let root = self.ivars().repo_root.clone();
        let handle = self.ivars().handle.clone();
        let at = self.at();
        let queued = access::local(
            &self.ivars().repo_root,
            move || {
                let repo = at.discover(&root)?;
                match action {
                    HunkAction::Stage => repo.stage_hunks(&diff, &[index]),
                    HunkAction::Unstage => repo.unstage_hunks(&diff, &[index]),
                    HunkAction::Discard => repo.discard_hunks(&diff, &[index]),
                }
            },
            move |result| handle.with(|tab| tab.hunk_done(result)),
        );
        if !queued {
            self.ivars().state.borrow_mut().end_hunk();
        }
    }

    fn hunk_done(&self, result: Option<ide_git::Result<()>>) {
        self.ivars().state.borrow_mut().end_hunk();
        match result {
            Some(Ok(())) => self.ui().show_message(None),
            Some(Err(error)) => self.ui().show_message(Some(&problem(&error).message)),
            None => self.ui().show_message(Some(t("Git ist unerwartet abgebrochen."))),
        }
        self.reload();
        (self.ivars().refresh_panels)();
    }
}

/// The diff of `path` on the git lane; `None` when the file has no changes on this side any more.
fn load(root: &Path, at: &At, path: &Path, staged: bool) -> Result<Option<FileDiff>, Problem> {
    let read = || -> ide_git::Result<Option<FileDiff>> {
        let repo = at.discover(root)?;
        let status = repo.status(access::status_options())?;
        let Some(entry) = status.entries.iter().find(|e| e.path == path) else {
            return Ok(None);
        };
        if !model::has_side(entry, staged) {
            return Ok(None);
        }
        let source = if staged {
            DiffSource::Staged
        } else {
            DiffSource::Unstaged
        };
        repo.diff_entry(entry, source)
    };
    read().map_err(|error| problem(&error))
}

/// What the worktree at `root` changed in `path` since `base`; a file new to it shows as new.
#[cfg(feature = "worktrees")]
fn load_since(root: &Path, at: &At, path: &Path, base: &CommitId) -> Result<Option<FileDiff>, Problem> {
    let read = || -> ide_git::Result<Option<FileDiff>> {
        let repo = at.discover(root)?;
        let diffs = repo.diff_since(base.as_str(), &[root.join(path)])?;
        Ok(diffs.into_iter().find(|d| d.path() == path))
    };
    read().map_err(|error| problem(&error))
}

fn load_commit(root: &Path, at: &At, path: &Path, hash: &CommitId) -> Result<Option<FileDiff>, Problem> {
    let read = || -> ide_git::Result<Option<FileDiff>> {
        let repo = at.discover(root)?;
        repo.diff_commit(hash, path)
    };
    read().map_err(|error| problem(&error))
}

fn load_version(root: &Path, at: &At, version: Option<Version>) -> Result<Option<FileDiff>, Problem> {
    let Some(Version { commit, file }) = version else {
        return Ok(None);
    };
    let read = || at.discover(root)?.one_commit(&commit).diff_of(&file);
    read().map_err(|error| problem(&error))
}

fn load_stash(root: &Path, at: &At, path: &Path, hash: &CommitId) -> Result<Option<FileDiff>, Problem> {
    let read = || -> ide_git::Result<Option<FileDiff>> {
        let repo = at.discover(root)?;
        repo.stashes().diff(hash, path)
    };
    read().map_err(|error| problem(&error))
}

#[cfg(feature = "selftest")]
impl DiffTab {
    /// Rows and hunks on view.
    pub(crate) fn counts(&self) -> (usize, usize) {
        let state = self.ivars().state.borrow();
        (state.rows.len(), state.diff.as_ref().map_or(0, |d| d.hunks.len()))
    }

    /// Selects every row, as ⌘A in the table does.
    pub(crate) fn select_all(&self) {
        let table = &self.ui().lines.table;
        let rows = objc2_foundation::NSRange::new(0, usize::try_from(table.numberOfRows()).unwrap_or(0));
        table.selectRowIndexes_byExtendingSelection(
            &objc2_foundation::NSIndexSet::indexSetWithIndexesInRange(rows),
            false,
        );
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
