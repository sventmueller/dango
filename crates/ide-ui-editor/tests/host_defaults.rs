//! What an app gets from the editor's `Host` and `Tools` without saying more: no preview beside an editor, the file's
//! name as its tab's title, no restoring editor, no history of a file, no debugger or tests; and that a preview gives
//! way to the next one. The editor these ask about is an AppKit view, made on the main thread alone, which the test
//! harness never runs a test on, so this test has a `main` of its own.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

mod support;

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use ide_core::LockIgnoringPoison;
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::Workspace;
use ide_ui_editor::{CopiesHost, EditorTextView, EventsHost, PreviewsHost, Settings, ToolsHost};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSMenuItem, NSTextInputClient};
use objc2_core_foundation::{CFRunLoop, CFString, kCFRunLoopDefaultMode};
use objc2_foundation::{NSRange, NSString};
use support::{STUB, WORKSPACE, state};

fn host_defaults(view: &EditorTextView) {
    let serial: EditorSerial = view.serial();
    STUB.toggle_preview(WORKSPACE, serial);
    assert!(
        !STUB.preview_shown(serial),
        "no preview shows beside an editor by default"
    );
    assert_eq!(STUB.tab_title(Path::new("/p/src/main.rs")), "main.rs");
    assert_eq!(ide_ui_editor::tab_title(Path::new("/p/README.md")), "README.md");
    assert!(!STUB.offers_file_history(WORKSPACE, Path::new("/p/a.md")));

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

/// Opens `path` as a preview and waits for its editor.
fn preview(path: &Path) -> Retained<EditorTextView> {
    ide_ui_editor::open_tab(&state(), &Workspace::new(WORKSPACE), path, 13.0, true);
    let editor = || {
        let open = state().editors().live();
        open.into_iter().find(|view| view.document().path() == Some(path))
    };
    // SAFETY: Reading a constant CoreFoundation exports.
    let default = unsafe { kCFRunLoopDefaultMode }.expect("CoreFoundation names its default mode");
    assert!(run_until(default, || editor().is_some()), "the file opens");
    editor().expect("the file is open")
}

/// A preview gives way to the next one, unless the user edited it, also in the turn of the next one.
fn an_edited_preview_stays() {
    let folder = std::env::temp_dir().join(format!("ide-previews-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder for the test");
    let file = |name: &str| {
        let path = folder.join(name);
        std::fs::write(&path, "one\n").expect("the file is written");
        path
    };
    let closed = || STUB.tabs.lock_ignoring_poison().closed.clone();
    let before = closed().len();
    let looked_at = ide_ui_editor::tab_of(&preview(&file("a.txt"))).expect("the editor knows its tab");
    let edited = preview(&file("b.txt"));
    assert_eq!(closed()[before..], [looked_at], "the earlier preview went");
    // SAFETY: The inserted object is an NSString, one of the two types this method accepts.
    unsafe { edited.insertText_replacementRange(&NSString::from_str("x"), NSRange::new(0, 0)) };
    let _ = preview(&file("c.txt"));
    assert_eq!(closed()[before..], [looked_at], "the edited preview stays");
    let _ = std::fs::remove_dir_all(&folder);
}

/// A quit that waits for a save turns the run loop in the mode of modal sessions alone, and hears of the save there.
fn a_waiting_quit_hears_of_its_save() {
    let folder = std::env::temp_dir().join(format!("ide-quit-save-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder for the test");
    let path = folder.join("a.txt");
    std::fs::write(&path, "one\n").expect("the file is written");
    ide_ui_editor::open_tab(&state(), &Workspace::new(WORKSPACE), &path, 13.0, false);
    let editor = || {
        let open = state().editors().live();
        open.into_iter().find(|view| view.document().path() == Some(&path))
    };
    // SAFETY: Reading a constant CoreFoundation exports.
    let default = unsafe { kCFRunLoopDefaultMode }.expect("CoreFoundation names its default mode");
    assert!(run_until(default, || editor().is_some()), "the file opens");
    let view = editor().expect("the file is open");
    // SAFETY: The inserted object is an NSString, one of the two types this method accepts.
    unsafe { view.insertText_replacementRange(&NSString::from_str("x"), NSRange::new(0, 0)) };

    let heard = Rc::new(Cell::new(None));
    let answer = heard.clone();
    ide_ui_editor::save_every(&state(), Box::new(move |saved| answer.set(Some(saved))));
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

    ide_ui_editor::new_untitled(&state(), &Workspace::new(WORKSPACE), 13.0);
    let editors = state().editors().live();
    assert_eq!(editors.len(), 1, "the untitled editor is open");
    let view = editors[0].clone();
    assert_eq!(view.workspace().map(Workspace::id), Some(WORKSPACE));
    assert!(ide_ui_editor::tab_of(&view).is_some(), "the editor knows its tab");

    host_defaults(&view);
    tools_defaults(mtm, &view);
    a_waiting_quit_hears_of_its_save();
    // Last, since the edited preview it leaves open has no folder to be saved in.
    an_edited_preview_stays();
    println!("editor host: the defaults answer as an app without tools");
}
