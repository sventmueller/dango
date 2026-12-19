//! The folder a window shows (E22, E56): reading it, asking once whether the user trusts it, naming it in the title
//! bar, and what reads it while the window shows it, its tree, the project search and Open Quickly. The parts that
//! live as long as the folder are in `lifecycle`, finding in it in `finding`, putting another folder in its place in
//! `replace`.

mod finding;
pub(super) mod lifecycle;
pub(super) mod replace;
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_ui_common::alert::{Alert, Role, first};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::NSWindow;
use splat_i18n::t;

use super::files::FileTree;
use super::quick_open::QuickOpenPanel;
use super::{Panel, SearchPanel, WindowController};
use crate::project::Project;
use crate::util::ns;
use ide_ui_files::Listing;

/// The window's folder and what reads it.
pub(super) struct State {
    /// The folder the window shows, as it was asked to.
    project: RefCell<Option<PathBuf>>,
    /// The machine of a remote workspace, whose folder on this Mac `project` is (E25).
    remote: RefCell<Option<Rc<ide_ui_remote::Remote>>>,
    /// The folder once it is read.
    workspace: RefCell<Option<Rc<Project>>>,
    files: RefCell<Option<FileTree>>,
    search: RefCell<Option<Retained<SearchPanel>>>,
    quick_open: RefCell<Option<Retained<QuickOpenPanel>>>,
    /// The first of `lifecycle::PARTS` that waits to attach after the launch's first frame.
    waiting_part: Cell<Option<usize>>,
    /// Counts the folders the window took up, so a part waiting for an earlier one does not attach.
    attachments: Cell<u64>,
    /// Whether the question whether the user trusts the folder waits for the window to show (`ask_waiting_trust`).
    trust_waits: Cell<bool>,
    /// Whether that question waits for the user to come to the window, which opened behind the others; its sheet would
    /// bring the window forward.
    trust_waits_for_key: Cell<bool>,
}

impl State {
    pub(super) fn new(project: Option<PathBuf>) -> State {
        State {
            project: RefCell::new(project),
            remote: RefCell::default(),
            workspace: RefCell::default(),
            files: RefCell::default(),
            search: RefCell::default(),
            quick_open: RefCell::default(),
            waiting_part: Cell::default(),
            attachments: Cell::default(),
            trust_waits: Cell::default(),
            trust_waits_for_key: Cell::default(),
        }
    }
}

/// A window's folder with what reads it and whether the user trusts it.
pub(crate) struct Folder<'a> {
    controller: &'a WindowController,
    state: &'a State,
}

impl WindowController {
    pub(crate) fn folder(&self) -> Folder<'_> {
        Folder {
            controller: self,
            state: &self.ivars().folder,
        }
    }
}

impl Folder<'_> {
    /// Reads the folder, shows its tree and asks once whether the user trusts it.
    pub(super) fn load_project(&self) {
        let state = self.state;
        if let Some(search) = state.search.borrow_mut().take() {
            search.stop();
        }
        if let Some(quick_open) = state.quick_open.take() {
            quick_open.close();
        }
        *state.files.borrow_mut() = None;
        ide_ui_files::detach(self.controller.context().files(), self.controller);
        *state.workspace.borrow_mut() = None;
        let remote = self
            .project()
            .and_then(|root| self.controller.context().remotes().of_folder(&root));
        let before = state.remote.replace(remote);
        if let Some(before) = before
            .filter(|before| !crate::window::remote_of(self.controller).is_some_and(|now| Rc::ptr_eq(&now, before)))
        {
            before.forget();
        }
        let Some(root) = self.project() else { return };
        let copy = crate::window::remote_of(self.controller).map(|remote| remote.watcher_hook());
        let project = match Project::open(&root, copy) {
            Ok(project) => Rc::new(project),
            Err(error) => {
                crate::diag::report("opening a folder", error);
                return;
            }
        };
        let tree = ide_ui_files::attach(
            self.controller.context().files(),
            self.controller,
            project.folder().clone(),
        );
        let search = SearchPanel::new(self.controller.mtm(), self.controller, project.root());
        self.controller.sidebar().set_files_page(&tree.page(), &tree.buttons());
        if let Some(page) = search.page() {
            self.controller.sidebar().set_panel_page(Panel::Search, page);
        }
        if let Some(header) = search.header() {
            self.controller.sidebar().set_panel_accessory(Panel::Search, header);
        }
        *state.files.borrow_mut() = Some(tree);
        *state.search.borrow_mut() = Some(search);
        *state.workspace.borrow_mut() = Some(project);
        self.folder_attached();
        super::welcome::came_back(self.controller);
        super::sidebar::follow_remote(self.controller);
        if !crate::project::is_trusted(&root) {
            self.ask_trust(root);
        }
    }

    /// The sheet that asks whether the folder may run what it configures itself (E22).
    fn ask_trust(&self, root: PathBuf) {
        // What a remote workspace starts runs on its machine; nothing of it may run on this Mac (E209).
        if crate::window::remote_of(self.controller).is_some() {
            return;
        }
        let Some(window) = self.controller.window() else { return };
        // AppKit turns off the tab bars of all windows while a sheet shows, so one on a window off screen, as a
        // workspace's that does not show, would leave the tabs on screen ignoring clicks.
        if !self.controller.workspace().is_on_screen() {
            self.state.trust_waits.set(true);
            return;
        }
        if crate::project::too_broad(&root) {
            let message = splat_i18n::tf("„{}“ lässt sich nicht als Ganzes vertrauen", &[&folder_name(&root)]);
            Alert::new(self.controller.mtm(), &message)
                .informative(t(
                    "Vertrauen gilt für alle Ordner darin, auch für später angelegte. Für den Benutzerordner, die \
                     Wurzel eines Volumes, Schreibtisch, Dokumente, Downloads und Library wäre das jeder Download und \
                     jedes geklonte Repo. Öffne den Projektordner selbst, um ihm zu vertrauen; hier kannst du lesen \
                     und bearbeiten, aber nichts startet.",
                ))
                .button(t("Eingeschränkt öffnen"), Role::Plain)
                .sheet(&window, |_| {});
            return;
        }
        let message = splat_i18n::tf("Vertraust du den Dateien in „{}“?", &[&folder_name(&root)]);
        let cx = self.controller.context().clone();
        let informative = format!(
            "{} {}",
            t(
                "In einem vertrauten Ordner dürfen Git-Hooks, Sprachserver aus dem Projekt und Agenten laufen. \
                 Eingeschränkt kannst du lesen und bearbeiten, aber nichts davon startet."
            ),
            t("Das Vertrauen gilt auch für alle Ordner darin, auch für später angelegte.")
        );
        Alert::new(self.controller.mtm(), &message)
            .informative(&informative)
            .button(t("Vertrauen"), Role::Plain)
            .button(t("Eingeschränkt öffnen"), Role::Plain)
            .sheet(&window, move |response| {
                if first(response) {
                    let trusted = root.clone();
                    crate::server_workspaces::trust(&cx, &root, move |cx| lifecycle::trust_changed(cx, &trusted));
                }
            });
    }

    /// Asks again whether the user trusts the folder, for a panel that waits for it.
    pub(crate) fn ask_trust_again(&self) {
        if let Some(root) = self.project_root()
            && !self.controller.workspace().is_away()
            && self.controller.window().is_some_and(|w| w.attachedSheet().is_none())
        {
            self.ask_trust(root);
        }
    }

    /// The folder's root, if the window has one open.
    pub(crate) fn project_root(&self) -> Option<PathBuf> {
        self.controller
            .ivars()
            .folder
            .workspace
            .borrow()
            .as_ref()
            .map(|p| p.root().to_path_buf())
    }

    /// Whether the window has its folder open and read.
    pub(super) fn has_workspace(&self) -> bool {
        self.state.workspace.borrow().is_some()
    }

    pub(crate) fn is_trusted(&self) -> bool {
        self.project_root()
            .is_some_and(|root| crate::project::is_trusted(&root))
    }

    pub(crate) fn project(&self) -> Option<PathBuf> {
        self.state.project.borrow().clone()
    }

    pub(super) fn set_project(&self, project: Option<PathBuf>) {
        *self.state.project.borrow_mut() = project;
        self.update_title();
        self.controller.sidebar().panels_follow_project();
        self.load_project();
        super::welcome::rebuild(self.controller);
    }

    pub(crate) fn update_title(&self) {
        for tab in self.controller.open_tabs() {
            self.update_title_of(&tab.window());
        }
        super::welcome::renamed(self.controller);
    }

    /// Names the workspace in the title bar of `window`, as its row does, over its folder; the tabs name their documents.
    pub(super) fn update_title_of(&self, window: &NSWindow) {
        let name = crate::window::workspaces::name_of(self.controller);
        if let Some(remote) = crate::window::remote_of(self.controller) {
            window.setTitle(&ns(&name.unwrap_or_else(|| remote.target().folder_name())));
            window.setSubtitle(&ns(&remote.place(None)));
            window.setRepresentedURL(None);
            return;
        }
        match self.project() {
            Some(path) => {
                window.setTitle(&ns(&name.unwrap_or_else(|| folder_name(&path))));
                window.setSubtitle(&ns(&crate::app::display_path(&path)));
                window.setRepresentedURL(Some(&objc2_foundation::NSURL::fileURLWithPath(&ns(
                    &path.to_string_lossy()
                ))));
            }
            None => {
                window.setTitle(&ns(name.as_deref().unwrap_or(ide_product::NAME)));
                window.setSubtitle(&ns(""));
            }
        }
    }

    /// Shows the folders the tree of `root` read, if the window has `root` open.
    pub(super) fn tree_listed(&self, root: &Path, listings: &[Listing]) {
        let state = self.state;
        let same = state.workspace.borrow().as_ref().is_some_and(|p| p.root() == root);
        if same && let Some(files) = state.files.borrow().as_ref() {
            files.listed(listings);
        }
    }

    /// Lets the tree list what Git ignores and the system hides, or leave it out again.
    pub(super) fn show_ignored_files(&self, on: bool) {
        if let Some(project) = self.state.workspace.borrow().as_ref() {
            project.set_options(ide_project::TreeOptions { show_ignored: on });
        }
    }

    /// Open Quickly of the window, once it opened.
    pub(super) fn quick_open_panel(&self) -> Option<Retained<QuickOpenPanel>> {
        self.state.quick_open.borrow().clone()
    }
}

/// The name of the folder at `path`, which its window bears.
pub(crate) fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Trusts `folder` as the user asked from a part of `controller`'s window, and tells every part of the windows on it.
pub(crate) fn trust_folder(controller: &WindowController, folder: &Path) {
    let trusted = folder.to_path_buf();
    crate::server_workspaces::trust(controller.context(), folder, move |cx| {
        lifecycle::trust_changed(cx, &trusted);
    });
}

/// Reads the folder of `controller`'s window again as a whole, as a remote workspace's copy changed more at once than
/// its watcher reports (E210).
pub(crate) fn rescan_folder(controller: &WindowController) {
    if let Some(project) = controller.ivars().folder.workspace.borrow().as_ref() {
        project.rescan();
    }
}

/// Lets the question whether the user trusts the folder of `controller`'s window wait until the window has the focus.
pub(in crate::window) fn ask_trust_once_key(controller: &WindowController) {
    controller.ivars().folder.trust_waits_for_key.set(true);
}

/// Asks whether the user trusts the folder of `controller`'s window once the window shows, if the question waited for
/// that.
pub(in crate::window) fn ask_waiting_trust(controller: &WindowController) {
    let waits = &controller.ivars().folder.trust_waits;
    if !waits.get() || !controller.workspace().is_on_screen() {
        return;
    }
    let for_key = &controller.ivars().folder.trust_waits_for_key;
    if for_key.get() && !controller.window().is_some_and(|window| window.isKeyWindow()) {
        return;
    }
    for_key.set(false);
    waits.set(false);
    if let Some(root) = controller
        .folder()
        .project_root()
        .filter(|root| !crate::project::is_trusted(root))
    {
        controller.folder().ask_trust(root);
    }
}

/// The machine of the remote workspace `controller`'s window shows, if it shows one (E25).
pub(crate) fn remote_of(controller: &WindowController) -> Option<Rc<ide_ui_remote::Remote>> {
    controller.ivars().folder.remote.borrow().clone()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::folder_name;

    #[test]
    fn a_window_is_named_after_its_folder_and_the_root_after_itself() {
        assert_eq!(folder_name(Path::new("/Users/a/dango")), "dango");
        assert_eq!(folder_name(Path::new("/")), "/");
    }
}
