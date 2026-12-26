//! A picture opens in a tab of its own through the default `Host`, which the next request for it only selects, and
//! says so when the decoding service gives no picture, as for a file that is gone or that no service decodes here.
//! The tab is an AppKit view, made on the main thread alone, which the test harness never runs a test on, so this test
//! has a `main` of its own.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::{
    AgentStatus, AppEnvHost, FilesHost, IdentityHost, NoticesHost, TabDecorHost, TabId, TabKind, TabsHost, TrustHost,
    WorkspaceId,
};
use ide_ui_preview::{Host, Pictures, Style};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAccessibility, NSApplication, NSColor, NSImageView, NSTextField, NSTextView, NSView, NSWindow};
use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSRunLoop};
use splat_i18n::{t, tf};

const WORKSPACE: WorkspaceId = WorkspaceId::new(1);

/// A tab the previews added: its kind, key, title and view.
struct Added {
    kind: TabKind,
    key: Option<String>,
    title: String,
    view: Retained<NSView>,
}

thread_local! {
    static TABS: RefCell<Vec<Added>> = const { RefCell::new(Vec::new()) };
    static SELECTED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The app as far as a picture's tab needs one: a workspace that keeps the tabs it gets, and the previews' defaults.
struct Stub;

static STUB: Stub = Stub;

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
        kind: TabKind,
        key: Option<String>,
        title: &str,
        view: Retained<NSView>,
    ) -> Option<TabId> {
        TABS.with_borrow_mut(|tabs| {
            tabs.push(Added {
                kind,
                key,
                title: title.to_string(),
                view,
            });
            Some(TabId::new(tabs.len() as u64))
        })
    }

    fn add_preview_tab(
        &self,
        workspace: WorkspaceId,
        kind: TabKind,
        key: Option<String>,
        title: &str,
        view: Retained<NSView>,
    ) -> Option<TabId> {
        self.add_tab(workspace, kind, key, title, view)
    }

    fn keep_tab(&self, _workspace: WorkspaceId, _tab: TabId) {}

    fn select_tab_with_key(&self, _workspace: WorkspaceId, key: &str) -> bool {
        let known = TABS.with_borrow(|tabs| tabs.iter().any(|tab| tab.key.as_deref() == Some(key)));
        if known {
            SELECTED.with_borrow_mut(|selected| selected.push(key.to_string()));
        }
        known
    }

    fn set_tab_title(&self, _workspace: WorkspaceId, _tab: TabId, _title: &str) {}

    fn select_tab(&self, _workspace: WorkspaceId, _tab: TabId) {}

    fn close_tab(&self, _workspace: WorkspaceId, _tab: TabId) {}

    fn selected_tab(&self, _workspace: WorkspaceId) -> Option<TabId> {
        None
    }

    fn tab_with_key(&self, _workspace: WorkspaceId, _key: &str) -> Option<TabId> {
        None
    }

    fn rekey_tab(&self, _workspace: WorkspaceId, _tab: TabId, _key: Option<String>) {}

    fn holds_tab(&self, _workspace: WorkspaceId, _tab: TabId) -> bool {
        false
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
    fn environment(&self, _wait: Duration) -> Option<Vec<(String, String)>> {
        None
    }
}

impl Host for Stub {
    fn style(&self) -> Style {
        Style {
            pictures: Pictures::Decoder,
            document_tab: TabKind::Preview,
            default_font_size: 13.0,
        }
    }

    fn text_view(&self, _editor: EditorSerial) -> Option<Retained<NSTextView>> {
        None
    }

    fn text(&self, _editor: EditorSerial) -> Option<ide_document::Text> {
        None
    }

    fn path(&self, _editor: EditorSerial) -> Option<PathBuf> {
        None
    }

    fn font_size(&self, _editor: EditorSerial) -> f64 {
        13.0
    }

    fn top_byte(&self, _editor: EditorSerial) -> Option<usize> {
        None
    }

    fn byte_y(&self, _editor: EditorSerial, _byte: usize, _near: bool) -> Option<f64> {
        None
    }

    fn show_beside(
        &self,
        _workspace: WorkspaceId,
        _editor: EditorSerial,
        _title: &str,
        _page: Retained<NSView>,
    ) -> Option<TabId> {
        None
    }

    fn hide_beside(&self, _editor: EditorSerial) {}

    fn document_key(&self, path: &Path) -> String {
        format!("document:{}", path.display())
    }

    fn drawing_key(&self, path: &Path) -> String {
        format!("drawing:{}", path.display())
    }
}

/// Runs the main run loop until `done`, at most ten seconds.
fn spin_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "{what} did not happen");
        // SAFETY: Reading a constant Foundation exports.
        let mode = unsafe { NSDefaultRunLoopMode };
        NSRunLoop::mainRunLoop().runMode_beforeDate(mode, &NSDate::dateWithTimeIntervalSinceNow(0.05));
    }
}

/// The picture and the note of the tab `index`.
fn parts(index: usize) -> (Retained<NSImageView>, Retained<NSTextField>) {
    let subviews = TABS.with_borrow(|tabs| tabs[index].view.subviews());
    let image = subviews
        .iter()
        .find_map(|view| view.downcast::<NSImageView>().ok())
        .expect("the page holds the picture");
    let note = subviews
        .iter()
        .find_map(|view| view.downcast::<NSTextField>().ok())
        .expect("the page holds the note");
    (image, note)
}

/// The tab `index` says the picture cannot show once the decode came back without one.
fn says_it_cannot_show(index: usize, name: &str) {
    let (image, note) = parts(index);
    assert_eq!(
        image.accessibilityLabel().map(|label| label.to_string()),
        Some(tf("Bild: {}", &[name])),
        "VoiceOver names the picture"
    );
    spin_until("the decode's answer", || {
        note.stringValue().to_string() == t("Das Bild lässt sich nicht anzeigen.")
    });
    assert!(image.image().is_none());
    assert!(!note.isHidden());
}

fn tab(index: usize) -> (TabKind, Option<String>, String) {
    TABS.with_borrow(|tabs| {
        let tab = &tabs[index];
        (tab.kind, tab.key.clone(), tab.title.clone())
    })
}

/// A picture that is gone opens a tab of the app's document kind that says so; asked again, its tab is selected.
fn a_missing_picture(folder: &Path) {
    let gone = folder.join("gone.png");
    assert!(ide_ui_preview::open_document(WORKSPACE, &gone, true));
    let key = format!("document:{}", gone.display());
    assert_eq!(tab(0), (TabKind::Preview, Some(key.clone()), "gone.png".to_string()));
    says_it_cannot_show(0, "gone.png");

    assert!(ide_ui_preview::open_document(WORKSPACE, &gone, false));
    assert_eq!(
        TABS.with_borrow(Vec::len),
        1,
        "the open tab is selected, not opened again"
    );
    assert_eq!(SELECTED.with_borrow(Clone::clone), [key]);
}

/// The drawing of a file that is no picture opens in a tab of its own, which says it cannot show it.
fn a_drawing_no_service_decodes(folder: &Path) {
    let junk = folder.join("junk.png");
    std::fs::write(&junk, b"no picture at all").expect("the scratch folder takes a file");
    ide_ui_preview::open_drawing(WORKSPACE, &junk);
    assert_eq!(
        tab(1),
        (
            TabKind::Preview,
            Some(format!("drawing:{}", junk.display())),
            tf("Vorschau: {}", &["junk.png"])
        )
    );
    says_it_cannot_show(1, "junk.png");
}

fn main() {
    let mtm = MainThreadMarker::new().expect("a test without the harness runs on the main thread");
    let _ = NSApplication::sharedApplication(mtm);
    ide_ui_common::workspace_host::install(&STUB);
    ide_ui_preview::install(&STUB);
    let folder = std::env::temp_dir().join(format!("preview-pictures-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("the temporary folder takes a folder");

    a_missing_picture(&folder);
    a_drawing_no_service_decodes(&folder);
    println!("pictures: a tab of their own, selected when asked again, and a note where nothing decodes");
}
