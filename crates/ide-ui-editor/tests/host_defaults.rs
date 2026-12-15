//! What an app gets from the editor's `Host` and `Tools` without saying more: no preview beside an editor, the file's
//! name as its tab's title, no restoring editor, no store, no debugger or tests, and a preview tab that the next one
//! replaces. The editor these ask about is an AppKit view, made on the main thread alone, which the test harness never
//! runs a test on, so this test has a `main` of its own.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;

use ide_core::LockIgnoringPoison;
use ide_document::recovery::Recovery;
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::{
    AgentStatus, AppEnvHost, FilesHost, IdentityHost, NoticesHost, TabDecorHost, TabId, TabKind, TabsHost, TrustHost,
    Workspace, WorkspaceId,
};
use ide_ui_editor::{EditorTextView, Host, NoCopies, Settings, State, Style};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSColor, NSMenuItem, NSView, NSWindow};

const WORKSPACE: WorkspaceId = WorkspaceId::new(1);

/// The tabs of the one workspace: each tab's id with its key, and the tabs closed.
#[derive(Default)]
struct Tabs {
    open: Vec<(TabId, Option<String>)>,
    closed: Vec<TabId>,
    next: u64,
}

/// The app as far as an editor needs one: a workspace that keeps its tabs in a list, and the editor's defaults.
struct Stub {
    tabs: Mutex<Tabs>,
}

thread_local! {
    static STATE: Rc<State> = Rc::new(State::default());
    #[cfg(feature = "lsp")]
    static LSP: Rc<ide_ui_lsp::LspState> = Rc::new(ide_ui_lsp::LspState::default());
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
    fn open_file(&self, _workspace: WorkspaceId, _path: &Path) {}
}

impl AppEnvHost for Stub {
    fn environment(&self, _wait: std::time::Duration) -> Option<Vec<(String, String)>> {
        None
    }
}

impl Host for Stub {
    fn state(&self) -> Rc<State> {
        STATE.with(Rc::clone)
    }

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

    fn copies(&self) -> Result<Recovery, NoCopies> {
        Err(NoCopies::Never("no copies in this test".into()))
    }

    fn set_tab_dirty(&self, _workspace: WorkspaceId, _tab: TabId, _dirty: bool) {}

    fn saved(&self, _workspace: WorkspaceId, _path: &Path, _renamed: bool) {}
}

#[cfg(feature = "lsp")]
impl ide_ui_lsp::EditorsHost for Stub {
    fn find_editor(&self, serial: EditorSerial) -> Option<Box<dyn ide_ui_lsp::editor::Editor>> {
        ide_ui_editor::find_editor(serial).map(ide_ui_editor::lsp_editor)
    }

    fn all_editors(&self) -> Vec<Box<dyn ide_ui_lsp::editor::Editor>> {
        ide_ui_editor::all_editors()
            .into_iter()
            .map(ide_ui_editor::lsp_editor)
            .collect()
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

    fn palette_color(&self, token: splat_markdown::highlight::Token) -> Retained<NSColor> {
        ide_ui_editor::palette_color(token)
    }
}

#[cfg(feature = "lsp")]
impl ide_ui_lsp::CopyHost for Stub {}

#[cfg(feature = "lsp")]
impl ide_ui_lsp::Host for Stub {
    fn state(&self) -> Rc<ide_ui_lsp::LspState> {
        LSP.with(Rc::clone)
    }

    fn show_hierarchy(&self, _window: WorkspaceId, _hierarchy: ide_ui_lsp::Hierarchy) {}

    fn is_trusted(&self, _folder: &Path) -> bool {
        false
    }
}

static STUB: Stub = Stub {
    tabs: Mutex::new(Tabs {
        open: Vec::new(),
        closed: Vec::new(),
        next: 0,
    }),
};

fn host_defaults(view: &EditorTextView) {
    let serial: EditorSerial = view.serial();
    STUB.opened(WORKSPACE, serial, Path::new("/p/a.md"));
    STUB.edited(serial, Some(Path::new("/p/a.md")));
    STUB.toggle_preview(WORKSPACE, serial);
    assert!(
        !STUB.preview_shown(serial),
        "no preview shows beside an editor by default"
    );
    STUB.closing(serial);
    assert_eq!(STUB.tab_title(Path::new("/p/src/main.rs")), "main.rs");
    assert_eq!(ide_ui_editor::tab_title(Path::new("/p/README.md")), "README.md");
    assert!(
        STUB.store(Path::new("/p/a.md")).is_none(),
        "a file of this Mac has no store"
    );

    let ran = Rc::new(Cell::new(false));
    let flag = ran.clone();
    let then: ide_ui_editor::Then = Box::new(move |_| flag.set(true));
    let given_back = STUB
        .when_restored(WORKSPACE, Path::new("/p/a.md"), then)
        .expect_err("without restoring, the callback comes back");
    assert!(!ran.get(), "the callback waits for the caller");
    given_back(view);
    assert!(ran.get());
}

fn tools_defaults(mtm: MainThreadMarker, view: &EditorTextView) {
    let tools = STUB.tools();
    tools.moved(view, true);
    let changes = ide_document::Document::untitled("")
        .replace_all("x")
        .expect("an untitled document takes text");
    tools.changed(view, &changes[0]);
    assert!(tools.line_marks(view).is_none());
    assert!(tools.gutter_menu(view, 0).is_none());
    assert!(tools.test_items(view, 0).is_empty());
    assert!(!tools.run_test(view, 0, false));
    assert!(!tools.run_test(view, 0, true));
    assert!(tools.test_mark(view, 0).is_none());
    assert!(tools.coverage(view).is_none());
    assert!(!tools.toggle_breakpoint(view, 0));
    assert_eq!(tools.paused_line(view), None);
    tools.draw_paused_line(view);
    assert!(!tools.is_paused(view));
    assert!(!tools.hover(view, 0));
    tools.attached(view);
    let item = NSMenuItem::new(mtm);
    assert_eq!(tools.validate(view, &item), None, "no menu item is the tools' own");
    tools.open_page(view);
    assert!(!tools.is_trusted(Path::new("/p")));
    tools.prediction_changed();
    tools.show_prediction_settings();
    assert!(tools.settings_window().is_none());
}

/// A second preview replaces the first one, which the user did not edit and which is still open.
fn preview_tabs(mtm: MainThreadMarker) {
    let page = || NSView::new(mtm);
    let first = STUB
        .add_preview_tab(WORKSPACE, Some("/p/a.png".into()), "a.png", page())
        .expect("the workspace takes the tab");
    assert!(STUB.tabs.lock_ignoring_poison().closed.is_empty());
    let second = STUB
        .add_preview_tab(WORKSPACE, Some("/p/b.png".into()), "b.png", page())
        .expect("the workspace takes the tab");
    assert_ne!(first, second);
    let tabs = STUB.tabs.lock_ignoring_poison();
    assert_eq!(tabs.closed, [first], "the earlier preview went");
    assert!(tabs.open.iter().any(|(id, _)| *id == second));
    drop(tabs);
    let keyless = STUB
        .add_preview_tab(WORKSPACE, None, "c", page())
        .expect("the workspace takes the tab");
    assert_eq!(
        STUB.tabs.lock_ignoring_poison().closed,
        [first, second],
        "a preview replaces the one before even without a key of its own"
    );
    let third = STUB
        .add_preview_tab(WORKSPACE, Some("/p/d.png".into()), "d.png", page())
        .expect("the workspace takes the tab");
    assert!(
        !STUB.tabs.lock_ignoring_poison().closed.contains(&keyless),
        "a preview without a key is not remembered as one to replace"
    );
    assert!(STUB.holds_tab(WORKSPACE, third));
}

fn main() {
    let mtm = MainThreadMarker::new().expect("a test without the harness runs on the main thread");
    let _ = NSApplication::sharedApplication(mtm);
    ide_ui_common::workspace_host::install(&STUB);
    ide_ui_editor::install(&STUB);
    #[cfg(feature = "lsp")]
    ide_ui_lsp::install(&STUB);

    assert_eq!(
        Settings::default(),
        Settings {
            font_size: 13.0,
            vim_mode: false,
            vim_clipboard: false,
            show_whitespace: false,
            wrap: false,
        }
    );

    ide_ui_editor::new_untitled(&Workspace::new(WORKSPACE), 13.0);
    let editors = ide_ui_editor::all_editors();
    assert_eq!(editors.len(), 1, "the untitled editor is open");
    let view = editors[0].clone();
    assert_eq!(view.workspace().map(Workspace::id), Some(WORKSPACE));
    assert!(ide_ui_editor::tab_of(&view).is_some(), "the editor knows its tab");

    host_defaults(&view);
    tools_defaults(mtm, &view);
    preview_tabs(mtm);
    println!("editor host: the defaults answer as an app without tools");
}
