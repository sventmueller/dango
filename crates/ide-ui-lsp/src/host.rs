//! The app as the language servers reach it beyond one editor (E99): the editors there are, the editor's font and
//! colours, the copies of remote workspaces, a window's call hierarchy, trust, and the state this crate keeps in the
//! running app.

use crate::EditorSerial;
use ide_ui_common::workspace_host::WorkspaceId;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSFont};

use crate::editor::{Editor, Ready};
use crate::hierarchy::Hierarchy;

/// What the language servers keep beyond one editor.
#[derive(Default)]
pub struct State {
    pub(crate) lsp_workspaces: crate::Workspaces,
    pub(crate) lsp_diagnostics: Arc<crate::AgentDiagnostics>,
    pub(crate) agent_actions: crate::agent_tools::Listed,
    pub(crate) server_leases: crate::Leases,
    pub(crate) inlay_requests: crate::inlay::InlayRequests,
    pub(crate) formatting: crate::Formatting,
    pub(crate) completion: crate::Completion,
    pub(crate) signature_help: crate::ShownSignature,
    pub(crate) code_actions: crate::CodeActions,
    pub(crate) location_sheet: crate::LocationSheets,
    pub(crate) joints: crate::joint::Joints,
    /// Whether editors show code lenses, read from the settings once and again after a change (E372).
    pub(crate) code_lens_on: std::cell::Cell<Option<bool>>,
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
    fn palette_color(&self, token: splat_markdown::highlight::Token) -> Retained<NSColor>;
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
    /// Prettier on the server of the remote workspace whose copy `root` is, once the user let it run programs there
    /// (E216); `None` for a folder of this Mac or before that.
    fn prettier_there(&self, root: &Path) -> Option<Arc<dyn crate::FormatThere>> {
        let _ = root;
        None
    }
}

/// What the language servers need of the app.
pub trait Host: EditorsHost + AppearanceHost + CopyHost {
    /// The crate's state in the running app.
    fn state(&self) -> Rc<State>;
    fn show_hierarchy(&self, window: WorkspaceId, hierarchy: Hierarchy);
    /// Whether the user trusts `folder`; nothing it configures runs before (E22).
    fn is_trusted(&self, folder: &Path) -> bool;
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

pub(crate) fn state() -> Rc<State> {
    host().state()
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

pub(crate) fn palette_color(token: splat_markdown::highlight::Token) -> Retained<NSColor> {
    host().palette_color(token)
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

pub(crate) fn prettier_there(root: &Path) -> Option<Arc<dyn crate::FormatThere>> {
    host().prettier_there(root)
}

pub(crate) fn defer(key: ide_ui_common::defer::Key, job: Box<dyn FnOnce()>) {
    host().defer(key, job);
}
