//! The app as far as an editor needs one, for the tests that make editors; they run on the main thread alone, which
//! the test harness never runs a test on, so each has a `main` of its own.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;
use ide_document::recovery::Recovery;
use ide_ui_common::previews::Previews;
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::{
    AgentStatus, AppEnvHost, FilesHost, IdentityHost, NoticesHost, TabDecorHost, TabId, TabKind, TabsHost, TrustHost,
    Workspace, WorkspaceId,
};
use ide_ui_editor::{NoCopies, Settings, State, Style};
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSView, NSWindow};

pub(crate) const WORKSPACE: WorkspaceId = WorkspaceId::new(1);

/// The tabs of the one workspace: each tab's id with its key, and the tabs closed.
#[derive(Default)]
pub(crate) struct Tabs {
    pub(crate) open: Vec<(TabId, Option<String>)>,
    pub(crate) closed: Vec<TabId>,
    next: u64,
}

/// The app as far as an editor needs one: a workspace that keeps its tabs in a list and opens a file there in a tab,
/// and the editor's defaults.
pub(crate) struct Stub {
    pub(crate) tabs: Mutex<Tabs>,
}

thread_local! {
    static STATE: State = State::default();
    static PREVIEWS: Previews = Previews::default();
}

/// The state of the test's editors.
pub(crate) fn state() -> State {
    STATE.with(State::clone)
}

impl IdentityHost for Stub {
    fn is_open(&self, workspace: WorkspaceId) -> bool {
        workspace == WORKSPACE
    }

    fn frontmost(&self) -> Option<WorkspaceId> {
        Some(WORKSPACE)
    }

    fn ns_window(&self, _workspace: WorkspaceId) -> Option<Retained<NSWindow>> {
        None
    }

    fn project_root(&self, _workspace: WorkspaceId) -> Option<PathBuf> {
        None
    }
}

impl TrustHost for Stub {
    fn is_trusted(&self, _workspace: WorkspaceId) -> bool {
        false
    }

    fn ask_trust_again(&self, _workspace: WorkspaceId) {}
}

impl TabsHost for Stub {
    fn add_tab(
        &self,
        _workspace: WorkspaceId,
        _kind: TabKind,
        key: Option<String>,
        _title: &str,
        _view: Retained<NSView>,
    ) -> Option<TabId> {
        let mut tabs = self.tabs.lock_ignoring_poison();
        tabs.next += 1;
        let id = TabId::new(tabs.next);
        tabs.open.push((id, key));
        Some(id)
    }

    fn add_preview_tab(
        &self,
        workspace: WorkspaceId,
        kind: TabKind,
        key: Option<String>,
        title: &str,
        view: Retained<NSView>,
    ) -> Option<TabId> {
        PREVIEWS.with(|previews| previews.add(self, workspace, (kind, key), title, view))
    }

    fn keep_tab(&self, workspace: WorkspaceId, tab: TabId) {
        PREVIEWS.with(|previews| previews.keep(workspace, tab));
    }

    fn select_tab_with_key(&self, workspace: WorkspaceId, key: &str) -> bool {
        self.tab_with_key(workspace, key).is_some()
    }

    fn set_tab_title(&self, _workspace: WorkspaceId, _tab: TabId, _title: &str) {}

    fn select_tab(&self, _workspace: WorkspaceId, _tab: TabId) {}

    fn close_tab(&self, _workspace: WorkspaceId, tab: TabId) {
        let mut tabs = self.tabs.lock_ignoring_poison();
        tabs.open.retain(|(id, _)| *id != tab);
        tabs.closed.push(tab);
    }

    fn selected_tab(&self, _workspace: WorkspaceId) -> Option<TabId> {
        self.tabs.lock_ignoring_poison().open.last().map(|(id, _)| *id)
    }

    fn tab_with_key(&self, _workspace: WorkspaceId, key: &str) -> Option<TabId> {
        let tabs = self.tabs.lock_ignoring_poison();
        tabs.open
            .iter()
            .find(|(_, k)| k.as_deref() == Some(key))
            .map(|(id, _)| *id)
    }

    fn rekey_tab(&self, _workspace: WorkspaceId, tab: TabId, key: Option<String>) {
        let mut tabs = self.tabs.lock_ignoring_poison();
        if let Some(entry) = tabs.open.iter_mut().find(|(id, _)| *id == tab) {
            entry.1 = key;
        }
    }

    fn holds_tab(&self, _workspace: WorkspaceId, tab: TabId) -> bool {
        self.tabs.lock_ignoring_poison().open.iter().any(|(id, _)| *id == tab)
    }
}

impl TabDecorHost for Stub {
    fn set_tab_status(&self, _workspace: WorkspaceId, _tab: TabId, _status: AgentStatus) {}

    fn set_tab_tint(&self, _workspace: WorkspaceId, _tab: TabId, _color: &NSColor) {}

    fn set_tab_four_colours(&self, _workspace: WorkspaceId, _tab: TabId, _colors: [Retained<NSColor>; 4]) {}
}

impl NoticesHost for Stub {
    fn show_notice(&self, _workspace: WorkspaceId, _text: &str) {}

    fn refresh_activity(&self, _workspace: WorkspaceId) {}
}

impl FilesHost for Stub {
    fn open_file(&self, workspace: WorkspaceId, path: &Path) {
        ide_ui_editor::open_tab(&state(), &Workspace::new(workspace), path, 13.0, false);
    }
}

impl AppEnvHost for Stub {
    fn environment(&self, _wait: std::time::Duration) -> Option<Vec<(String, String)>> {
        None
    }
}

impl ide_ui_editor::SettingsHost for Stub {
    fn style(&self) -> Style {
        Style {
            tab: TabKind::Editor,
            comparison: TabKind::Diff,
            canonical_paths: false,
            own_format_bar: false,
            fixed_insets: false,
            splat_in_context_menu: false,
            redraw_painted_lines: false,
        }
    }

    fn settings(&self) -> Settings {
        Settings::default()
    }

    fn set_vim_mode(&self, _on: bool) {}

    fn set_show_whitespace(&self, _on: bool) {}
}

impl ide_ui_editor::CopiesHost for Stub {
    fn copies(&self) -> Result<Recovery, NoCopies> {
        Err(NoCopies::Never("no copies in this test".into()))
    }

    fn history(&self) -> Option<ide_document::history::History> {
        None
    }
}

impl ide_ui_editor::DiskHost for Stub {
    fn store(&self, _path: &Path) -> Option<Arc<dyn ide_document::Store>> {
        None
    }

    fn charset(&self, _path: &Path) -> Option<ide_document::Charset> {
        None
    }

    fn set_charset(&self, _path: &Path, _charset: Option<ide_document::Charset>) {}
}

impl ide_ui_editor::EventsHost for Stub {
    fn set_tab_dirty(&self, _workspace: WorkspaceId, _tab: TabId, _dirty: bool) {}

    fn saved(&self, _workspace: WorkspaceId, _path: &Path, _renamed: bool) {}

    fn opened(&self, _workspace: WorkspaceId, _editor: EditorSerial, _path: &Path) {}

    fn edited(&self, _editor: EditorSerial, _path: Option<&Path>) {}

    fn closing(&self, _editor: EditorSerial) {}

    fn stage_resolved(&self, _workspace: WorkspaceId, _path: &Path, _content: Option<Vec<u8>>) {}
}

#[cfg(feature = "prediction")]
impl ide_ui_editor::PredictionHost for Stub {
    fn is_trusted(&self, _root: &Path) -> bool {
        false
    }

    fn prediction_changed(&self) {}

    fn show_prediction_settings(&self) {}

    fn settings_window(&self) -> Option<Retained<NSWindow>> {
        None
    }
}

impl ide_ui_editor::PreviewsHost for Stub {}

impl ide_ui_editor::ToolsHost for Stub {}

#[cfg(feature = "lsp")]
impl ide_ui_lsp::EditorsHost for Stub {
    fn find_editor(&self, serial: EditorSerial) -> Option<Box<dyn ide_ui_lsp::editor::Editor>> {
        ide_ui_editor::find_editor(&state(), serial).map(ide_ui_editor::lsp_editor)
    }

    fn all_editors(&self) -> Vec<Box<dyn ide_ui_lsp::editor::Editor>> {
        let open = state().editors().live();
        open.into_iter().map(ide_ui_editor::lsp_editor).collect()
    }

    fn editor_in(&self, _window: WorkspaceId, _path: &Path) -> Option<Box<dyn ide_ui_lsp::editor::Editor>> {
        None
    }

    fn when_editor_ready(&self, _window: WorkspaceId, _path: &Path, _ready: ide_ui_lsp::editor::Ready) -> bool {
        false
    }
}

#[cfg(feature = "lsp")]
impl ide_ui_lsp::AppearanceHost for Stub {
    fn code_font(&self, size: f64) -> Retained<objc2_app_kit::NSFont> {
        ide_ui_editor::code_font(size)
    }
}

#[cfg(feature = "lsp")]
impl ide_ui_lsp::CopyHost for Stub {
    fn store(&self, _path: &Path) -> Option<Arc<dyn ide_document::Store>> {
        None
    }

    fn copy_of(&self, _folder: &Path) -> Option<ide_lsp::InCopy> {
        None
    }

    fn is_copy(&self, _folder: &Path) -> bool {
        false
    }

    fn prettier_there(&self, _root: &Path) -> Option<Arc<dyn ide_ui_lsp::FormatThere>> {
        None
    }
}

#[cfg(feature = "lsp")]
impl ide_ui_lsp::Host for Stub {
    fn show_hierarchy(&self, _window: WorkspaceId, _hierarchy: ide_ui_lsp::Hierarchy) {}

    fn is_trusted(&self, _folder: &Path) -> bool {
        false
    }

    fn license_dialog(&self) -> Option<ide_ui_lsp::LicenseDialog> {
        None
    }

    fn secrets(&self) -> Option<Arc<dyn ide_ui_lsp::SecretStore>> {
        None
    }

    fn tell_server(&self, _: &std::path::Path, _: bool) -> Box<dyn FnOnce() + Send> {
        Box::new(|| {})
    }

    fn show_tools_page(&self) {}

    fn tools_changed(&self) {}

    fn extensions_changed(&self) {}

    fn defer(&self, _key: ide_ui_common::defer::Key, job: Box<dyn FnOnce()>) {
        job();
    }
}

pub(crate) static STUB: Stub = Stub {
    tabs: Mutex::new(Tabs {
        open: Vec::new(),
        closed: Vec::new(),
        next: 0,
    }),
};

/// Makes the stub the app of the workspace host, the editors and their language servers.
pub(crate) fn install() {
    ide_ui_common::workspace_host::install(&STUB);
    ide_ui_editor::install(&STUB);
    #[cfg(feature = "lsp")]
    ide_ui_lsp::install(&STUB);
}
