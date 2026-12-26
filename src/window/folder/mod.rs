//! The folder a window shows (E22, E56): reading it, asking once whether the user trusts it, naming it in the title
//! bar, and what reads it while the window shows it, its tree, the project search and Open Quickly. The parts that
//! live as long as the folder are in `lifecycle`, finding in it in `finding`, putting another folder in its place in
//! `replace`, and reading it off the main thread, and what waits for that, in `reading`.

mod finding;
pub(super) mod lifecycle;
mod reading;
pub(super) mod replace;
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_ui_common::alert::{Alert, Role, first};
use ide_window_model::question::Question;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::NSWindow;
use splat_i18n::t;

use super::quick_open::QuickOpenPanel;
use super::{Panel, SearchPanel, WindowController};
use crate::project::{Opened, Project};
use crate::util::ns;
use crate::window::AppContext;
use ide_ui_files::FileTree;
use ide_ui_files::Listing;

/// The window's folder and what reads it.
pub(super) struct State {
    /// The folder the window shows, as it was asked to.
    project: RefCell<Option<PathBuf>>,
    /// The machine of a remote workspace, whose folder on this Mac `project` is.
    remote: RefCell<Option<Rc<ide_ui_remote::Remote>>>,
    /// The folder once it is read.
    workspace: RefCell<Option<Rc<Project>>>,
    files: RefCell<Option<FileTree>>,
    search: RefCell<Option<Retained<SearchPanel>>>,
    quick_open: RefCell<Option<Retained<QuickOpenPanel>>>,
    attachments: lifecycle::Attachments,
    reading: reading::Reading<reading::Waiting>,
    trust: Question,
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
            attachments: lifecycle::Attachments::default(),
            reading: reading::Reading::default(),
            trust: Question::default(),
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
    /// Lets go of the folder before and reads the window's; once it is there, the window shows its tree and asks once
    /// whether the user trusts it.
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
        match self.project() {
            Some(root) => self.read(root),
            None => state.reading.end(),
        }
    }

    /// Shows the folder `opened`, whose tree reads its root from now on; `late` when the window showed without it.
    fn take_up(&self, opened: Opened, late: bool) {
        let state = self.state;
        let trusted = opened.is_trusted();
        let project = Rc::new(Project::of(opened));
        let root = project.root().to_path_buf();
        let tree = ide_ui_files::attach(
            self.controller.context().files(),
            self.controller,
            project.folder().clone(),
        );
        let search = SearchPanel::new(self.controller.mtm(), self.controller, &root);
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
        self.controller.sidebar().follow_remote();
        if late {
            lifecycle::came_late(self.controller, &root, trusted);
        }
        if !trusted {
            self.ask_trust(root);
        }
    }

    /// Asks whether the folder at `root`, unless the user trusts it by now, may run what it configures itself.
    fn ask_trust(&self, root: PathBuf) {
        // What a remote workspace starts runs on its machine; nothing of it may run on this Mac.
        if crate::window::remote_of(self.controller).is_some() {
            return;
        }
        // AppKit turns off the tab bars of all windows while a sheet shows, so one on a window off screen, as a
        // workspace's that does not show, would leave the tabs on screen ignoring clicks.
        if !self.controller.workspace().is_on_screen() {
            self.state.trust.wait();
            return;
        }
        let (back, id) = (self.controller.context().back(), self.controller.id().get());
        let asked = root.clone();
        let asking = ide_ui_common::disk::asked(
            &ide_core::lane::READS,
            "asking whether a folder is trusted",
            move || (!crate::trust::is_trusted_on_disk(&asked)).then(|| crate::trust::too_broad(&asked)),
            move |untrusted: Option<bool>| {
                back.with(|cx| {
                    let controller = cx.windows().get(id).filter(|controller| !controller.is_closed());
                    if let (Some(too_broad), Some(controller)) = (untrusted, controller)
                        && controller.folder().project_root().as_ref() == Some(&root)
                    {
                        controller.folder().show_trust_question(root, too_broad);
                    }
                });
            },
        );
        if !asking {
            self.state.trust.wait();
        }
    }

    /// The sheet that asks whether the folder may run what it configures itself, or says that it is `too_broad` for that.
    fn show_trust_question(&self, root: PathBuf, too_broad: bool) {
        let Some(window) = self.controller.window() else { return };
        // The window may have left the screen or shown another sheet while the disk was asked.
        if !self.controller.workspace().is_on_screen() || window.attachedSheet().is_some() {
            self.state.trust.wait();
            return;
        }
        if too_broad {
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
                    cx.beyond().workspaces.trust(
                        &cx,
                        &root,
                        Box::new(move |cx| lifecycle::trust_changed(cx, &trusted)),
                    );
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

    /// The folder's root, if the window has one open and read; [`Folder::when_ready`] waits for it.
    pub(crate) fn project_root(&self) -> Option<PathBuf> {
        self.state.workspace.borrow().as_ref().map(|p| p.root().to_path_buf())
    }

    /// The session `session` as it was found when the folder was opened.
    pub(super) fn past_session(&self, session: &str) -> Option<ide_ui_agent::PastSession> {
        self.state.workspace.borrow().as_ref()?.past_session(session)
    }

    /// Whether the window has its folder open and read.
    pub(super) fn has_workspace(&self) -> bool {
        self.state.workspace.borrow().is_some()
    }

    pub(crate) fn is_trusted(&self) -> bool {
        self.project_root()
            .is_some_and(|root| crate::trust::is_trusted(self.controller.context(), &root))
    }

    /// [`Folder::is_trusted`] for what only shows it, without waiting for the disk again.
    pub(crate) fn shows_trusted(&self) -> bool {
        self.project_root()
            .is_some_and(|root| crate::trust::shows_trusted(self.controller.context(), &root))
    }

    pub(crate) fn project(&self) -> Option<PathBuf> {
        self.state.project.borrow().clone()
    }

    pub(super) fn set_project(&self, project: Option<PathBuf>) {
        *self.state.project.borrow_mut() = project;
        self.controller.workspace().stays();
        self.update_title();
        self.controller.sidebar().panels_follow_project();
        self.load_project();
        super::welcome::rebuild(self.controller);
    }

    pub(crate) fn update_title(&self) {
        for tab in self.controller.tabs().all() {
            self.update_title_of(&tab.window());
        }
        super::welcome::renamed(self.controller);
    }

    /// Names the workspace in the title bar of `window`, as its row does, over its folder; the tabs name their documents.
    pub(super) fn update_title_of(&self, window: &NSWindow) {
        let name = crate::window::workspaces::name_of(self.controller);
        let bar = match crate::window::remote_of(self.controller) {
            Some(remote) => TitleBar::remote(name, remote.target().folder_name(), remote.place(None)),
            None => TitleBar::local(name, self.project()),
        };
        window.setTitle(&ns(&bar.title));
        window.setSubtitle(&ns(&bar.subtitle));
        let url = bar
            .file
            .map(|file| objc2_foundation::NSURL::fileURLWithPath(&ns(&file.to_string_lossy())));
        window.setRepresentedURL(url.as_deref());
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

    pub(super) fn quick_open_panel(&self) -> Option<Retained<QuickOpenPanel>> {
        self.state.quick_open.borrow().clone()
    }
}

#[derive(Debug, PartialEq, Eq)]
struct TitleBar {
    title: String,
    subtitle: String,
    /// The folder behind the title's icon.
    file: Option<PathBuf>,
}

impl TitleBar {
    /// Of a workspace on another machine, named `name` by the user or after its folder, which is at `place`; its copy
    /// on this Mac is not what the user works in, so the title offers no folder.
    fn remote(name: Option<String>, folder: String, place: String) -> TitleBar {
        TitleBar {
            title: name.unwrap_or(folder),
            subtitle: place,
            file: None,
        }
    }

    /// Of the folder `project` on this Mac, or of a window without one.
    fn local(name: Option<String>, project: Option<PathBuf>) -> TitleBar {
        TitleBar {
            title: name.unwrap_or_else(|| {
                project
                    .as_deref()
                    .map_or_else(|| ide_product::NAME.to_owned(), folder_name)
            }),
            subtitle: project
                .as_deref()
                .map(ide_ui_common::panel::display_path)
                .unwrap_or_default(),
            file: project,
        }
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
    let cx = controller.context();
    let then = Box::new(move |cx: &Rc<AppContext>| lifecycle::trust_changed(cx, &trusted));
    cx.beyond().workspaces.trust(cx, folder, then);
}

/// Reads the folder of `controller`'s window again as a whole, as a remote workspace's copy changed more at once than
/// its watcher reports.
pub(crate) fn rescan_folder(controller: &WindowController) {
    if let Some(project) = controller.folder().state.workspace.borrow().as_ref() {
        project.rescan();
    }
}

/// Lets the question whether the user trusts the folder of `controller`'s window wait until the window has the focus.
pub(in crate::window) fn ask_trust_once_key(controller: &WindowController) {
    controller.folder().state.trust.wait_for_key();
}

/// Asks whether the user trusts the folder of `controller`'s window once the window shows, if the question waited for
/// that.
pub(in crate::window) fn ask_waiting_trust(controller: &WindowController) {
    let on_screen = || controller.workspace().is_on_screen();
    let is_key = || controller.window().is_some_and(|window| window.isKeyWindow());
    if !controller.folder().state.trust.is_due(on_screen, is_key) {
        return;
    }
    if let Some(root) = controller.folder().project_root() {
        controller.folder().ask_trust(root);
    }
}

pub(crate) fn remote_of(controller: &WindowController) -> Option<Rc<ide_ui_remote::Remote>> {
    controller.folder().state.remote.borrow().clone()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{TitleBar, folder_name};

    #[test]
    fn a_window_is_named_after_its_folder_and_the_root_after_itself() {
        assert_eq!(folder_name(Path::new("/Users/a/dango")), "dango");
        assert_eq!(folder_name(Path::new("/")), "/");
    }

    #[test]
    fn the_title_bar_names_the_workspace_over_its_folder() {
        let path = Path::new("/Volumes/x/dango");
        let bar = TitleBar::local(None, Some(path.into()));
        assert_eq!((&*bar.title, &*bar.subtitle), ("dango", "/Volumes/x/dango"));
        assert_eq!(bar.file.as_deref(), Some(path));
        let named = TitleBar::local(Some("Editor".into()), Some(path.into()));
        assert_eq!((named.title, named.subtitle), ("Editor".into(), bar.subtitle));
    }

    #[test]
    fn a_window_without_a_folder_bears_the_products_name() {
        let bar = TitleBar::local(None, None);
        assert_eq!((&*bar.title, &*bar.subtitle, bar.file), (ide_product::NAME, "", None));
    }

    #[test]
    fn a_remote_workspace_says_where_it_is_and_offers_no_folder_of_this_mac() {
        let bar = TitleBar::remote(None, "api".into(), "box:/srv/api".into());
        assert_eq!((&*bar.title, &*bar.subtitle, bar.file), ("api", "box:/srv/api", None));
        assert_eq!(
            TitleBar::remote(Some("Dienst".into()), "api".into(), String::new()).title,
            "Dienst"
        );
    }
}
