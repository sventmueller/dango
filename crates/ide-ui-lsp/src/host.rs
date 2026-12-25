//! The app as the language servers reach it beyond one editor (E99): the editors there are, the editor's font and
//! colours, the copies of remote workspaces, a window's call hierarchy, trust, and the state this crate keeps in the
//! running app.

use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::util::main_soon;
use ide_ui_common::workspace_host::WorkspaceId;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ide_lsp::{HierarchyItem, Server};
use ide_project::prettier::Outcome;
use ide_secrets::SecretStore;

use objc2::rc::Retained;
use objc2_app_kit::NSFont;

use crate::editor::{Editor, Ready};
use crate::state::ViewState;

pub use crate::state::State;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HierarchyKind {
    Calls,
    Types,
}

/// Which way a hierarchy goes from its root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Callers,
    Callees,
    Supertypes,
    Subtypes,
}

/// The hierarchy around a symbol: the items the server prepared and the server that knows their neighbours.
#[derive(Clone)]
pub struct Hierarchy {
    pub kind: HierarchyKind,
    /// The items the server prepared for the symbol.
    pub roots: Vec<HierarchyItem>,
    /// The window folder whose editors open the places.
    pub folder: PathBuf,
    pub(crate) server: Server,
}

/// Prettier on the server of a remote workspace (E216).
pub trait FormatThere: Send + Sync {
    /// Formats `text` as the file `file` of the copy, waiting at most `limit`.
    fn format(&self, file: &Path, text: &str, limit: Duration) -> Outcome;
}

/// The open editors, as the language servers find them.
pub trait EditorsHost {
    fn find_editor(&self, serial: EditorSerial) -> Option<Box<dyn Editor>>;
    /// Every open editor, in every window.
    fn all_editors(&self) -> Vec<Box<dyn Editor>>;
    fn editor_in(&self, window: WorkspaceId, path: &Path) -> Option<Box<dyn Editor>>;
    /// Queues a callback to a restored editor still loading, if there is one.
    fn when_editor_ready(&self, window: WorkspaceId, path: &Path, ready: Ready) -> bool;
}

/// How code looks in the editor, which hovers, completions and tokens take on.
pub trait AppearanceHost {
    /// The editor's font of code at `size` points.
    fn code_font(&self, size: f64) -> Retained<NSFont>;
}

/// The copies of remote workspaces on this Mac, which an app without remote workspaces does not have.
pub trait CopyHost {
    /// How a workspace edit changes `path` when it is in the copy of a remote workspace: on its server (E211).
    fn store(&self, path: &Path) -> Option<Arc<dyn ide_document::Store>> {
        let _ = path;
        None
    }
    /// The remote workspace's copy `folder` lies in, whose servers run restricted though it is never trusted (E213).
    fn copy_of(&self, folder: &Path) -> Option<ide_lsp::InCopy> {
        let _ = folder;
        None
    }
    /// Whether `folder` lies in such a copy; asked from any thread.
    fn is_copy(&self, folder: &Path) -> bool {
        let _ = folder;
        false
    }
    /// Prettier on the server of the remote workspace whose copy `root` is, once the user let it run programs there
    /// (E216); `None` for a folder of this Mac or before that.
    fn prettier_there(&self, root: &Path) -> Option<Arc<dyn FormatThere>> {
        let _ = root;
        None
    }
}

/// Shows the license of a tool over the window of an editor, or of the settings without one, and tells whether the user
/// accepted it.
pub type LicenseDialog = fn(Option<&dyn Editor>, ide_lsp::Tool) -> bool;

/// What the language servers need of the app.
pub trait Host: EditorsHost + AppearanceHost + CopyHost {
    /// The crate's state in the running app.
    fn state(&self) -> Rc<State>;
    fn show_hierarchy(&self, window: WorkspaceId, hierarchy: Hierarchy);
    /// Whether the user trusts `folder`; nothing it configures runs before (E22).
    fn is_trusted(&self, folder: &Path) -> bool;
    /// The dialog that shows the license of a tool and tells whether the user accepted it (E556); `None` in an app
    /// without one, which then installs no such tool.
    fn license_dialog(&self) -> Option<LicenseDialog> {
        None
    }
    /// The app's store of secrets, which keeps the license key of PHP's server (E556); `None` in an app without one,
    /// which then keeps no such key.
    fn secrets(&self) -> Option<Arc<dyn SecretStore>> {
        None
    }
    /// Opens the settings page that lists the languages and their tools.
    fn show_tools_page(&self) {}
    /// How the tools stand changed, for an open page that shows them.
    fn tools_changed(&self) {}
    /// The rights, troubles or servers of installed extensions changed, for an open page that shows them.
    fn extensions_changed(&self) {}
    /// Runs `job`, an update that may wait while the user gives input, in place of one of `key` that has not run yet
    /// (E331); at once where the app has no such queue.
    fn defer(&self, key: ide_ui_common::defer::Key, job: Box<dyn FnOnce()>) {
        let _ = key;
        job();
    }
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the language servers belong to; once, before the first editor opens.
    pub fn install(Host);
    fn host() expects "the app installs its host before the first editor";
}

impl ViewState {
    /// The state of the new editor `serial`.
    pub fn new(serial: EditorSerial) -> ViewState {
        ViewState {
            serial,
            shared: state(),
            ..ViewState::default()
        }
    }
}

pub(crate) fn state() -> Rc<State> {
    host().state()
}

/// Runs `work` with the state on the main thread.
pub(crate) fn soon(work: impl FnOnce(&State) + Send + 'static) {
    main_soon(move || work(&state()));
}

pub(crate) fn find_editor(serial: EditorSerial) -> Option<Box<dyn Editor>> {
    host().find_editor(serial)
}

pub(crate) fn all_editors() -> Vec<Box<dyn Editor>> {
    host().all_editors()
}

pub(crate) fn editor_in(window: WorkspaceId, path: &Path) -> Option<Box<dyn Editor>> {
    host().editor_in(window, path)
}

pub(crate) fn when_editor_ready(window: WorkspaceId, path: &Path, ready: Ready) -> bool {
    host().when_editor_ready(window, path, ready)
}

pub(crate) fn show_hierarchy(window: WorkspaceId, hierarchy: Hierarchy) {
    host().show_hierarchy(window, hierarchy);
}

pub(crate) fn code_font(size: f64) -> Retained<NSFont> {
    host().code_font(size)
}

pub(crate) fn is_trusted(folder: &Path) -> bool {
    host().is_trusted(folder)
}

pub(crate) fn store(path: &Path) -> Option<Arc<dyn ide_document::Store>> {
    host().store(path)
}

pub(crate) fn copy_of(folder: &Path) -> Option<ide_lsp::InCopy> {
    host().copy_of(folder)
}

pub(crate) fn is_copy(folder: &Path) -> bool {
    host().is_copy(folder)
}

pub(crate) fn prettier_there(root: &Path) -> Option<Arc<dyn FormatThere>> {
    host().prettier_there(root)
}

pub(crate) fn license_dialog() -> Option<LicenseDialog> {
    host().license_dialog()
}

pub(crate) fn secrets() -> Option<Arc<dyn SecretStore>> {
    host().secrets()
}

pub(crate) fn show_tools_page() {
    host().show_tools_page();
}

pub(crate) fn tools_changed() {
    host().tools_changed();
}

pub(crate) fn extensions_changed() {
    host().extensions_changed();
}

pub(crate) fn defer(key: ide_ui_common::defer::Key, job: Box<dyn FnOnce()>) {
    host().defer(key, job);
}
