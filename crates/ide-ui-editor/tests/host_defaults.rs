//! What an app gets from the editor's `Host` and `Tools` without saying more: no preview beside an editor, the file's
//! name as its tab's title, no restoring editor, no store, no debugger or tests, and a preview tab that the next one
//! replaces. The editor these ask about is an AppKit view, made on the main thread alone, which the test harness never
//! runs a test on, so this test has a `main` of its own.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

mod support;

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use ide_core::LockIgnoringPoison;
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::{TabsHost, Workspace};
use ide_ui_editor::{CopiesHost, DiskHost, EditorTextView, EventsHost, PreviewsHost, Settings, ToolsHost};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSMenuItem, NSTextInputClient, NSView};
use objc2_core_foundation::{CFRunLoop, CFString, kCFRunLoopDefaultMode};
use objc2_foundation::{NSRange, NSString};
use support::{STUB, WORKSPACE};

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

/// Turns the main run loop in `mode` until `done` holds, for at most five seconds; whether it does.
fn run_until(mode: &CFString, done: impl Fn() -> bool) -> bool {
    for _ in 0..100 {
        CFRunLoop::run_in_mode(Some(mode), 0.05, false);
        if done() {
            return true;
        }
    }
    false
}

/// A quit that waits for a save turns the run loop in the mode of modal sessions alone, and hears of the save there.
fn a_waiting_quit_hears_of_its_save() {
    let folder = std::env::temp_dir().join(format!("ide-quit-save-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder for the test");
    let path = folder.join("a.txt");
    std::fs::write(&path, "one\n").expect("the file is written");
    ide_ui_editor::open_tab(&Workspace::new(WORKSPACE), &path, 13.0, false);
    let editor = || {
        ide_ui_editor::all_editors()
            .into_iter()
            .find(|view| view.document().path() == Some(&path))
    };
    // SAFETY: Reading a constant CoreFoundation exports.
    let default = unsafe { kCFRunLoopDefaultMode }.expect("CoreFoundation names its default mode");
    assert!(run_until(default, || editor().is_some()), "the file opens");
    let view = editor().expect("the file is open");
    // SAFETY: The inserted object is an NSString, one of the two types this method accepts.
    unsafe { view.insertText_replacementRange(&NSString::from_str("x"), NSRange::new(0, 0)) };

    let heard = Rc::new(Cell::new(None));
    let answer = heard.clone();
    ide_ui_editor::save_every(Box::new(move |saved| answer.set(Some(saved))));
    let modal = CFString::from_static_str("NSModalPanelRunLoopMode");
    assert!(
        run_until(&modal, || heard.get().is_some()),
        "the quit hears of the save"
    );
    assert_eq!(heard.get(), Some(true));
    assert_eq!(std::fs::read_to_string(&path).ok().as_deref(), Some("xone\n"));
    let _ = std::fs::remove_dir_all(&folder);
}

fn main() {
    let mtm = MainThreadMarker::new().expect("a test without the harness runs on the main thread");
    let _ = NSApplication::sharedApplication(mtm);
    support::install();

    assert_eq!(
        Settings::default(),
        Settings {
            font_size: 13.0,
            vim_mode: false,
            vim_clipboard: false,
            show_whitespace: false,
            wrap: false,
            sticky_lines: 5,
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
    a_waiting_quit_hears_of_its_save();
    println!("editor host: the defaults answer as an app without tools");
}
