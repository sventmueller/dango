//! An editor follows its file and its document: a change on disk is compared away from the main thread and goes into the
//! view only on the text it was compared with, a read-only text follows its file as well and refuses Vim's changes, and
//! a view that missed a change of its document takes the text anew. Editors are AppKit views, made on the main thread
//! alone, which the test harness never runs a test on, so this test has a `main` of its own.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

mod support;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use ide_document::Edit;
use ide_ui_common::workspace_host::Workspace;
use ide_ui_editor::EditorTextView;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{NSApplication, NSTextInputClient};
use objc2_core_foundation::{CFRunLoop, kCFRunLoopDefaultMode};
use objc2_foundation::{NSRange, NSString};
use support::{WORKSPACE, state};

/// Runs the main run loop, which takes the answers of the lanes, until `done` holds, for at most ten seconds; whether
/// it does.
fn run_until(done: impl Fn() -> bool) -> bool {
    // SAFETY: Reading a constant CoreFoundation exports.
    let mode = unsafe { kCFRunLoopDefaultMode };
    for _ in 0..500 {
        CFRunLoop::run_in_mode(mode, 0.02, false);
        if done() {
            return true;
        }
    }
    false
}

/// The file `name` with `text` and the editor of its tab.
fn open(folder: &Path, name: &str, text: &str, mode: u32) -> (PathBuf, Retained<EditorTextView>) {
    let file = folder.join(name);
    write(&file, text, mode);
    ide_ui_editor::open_tab(&state(), &Workspace::new(WORKSPACE), &file, 13.0, false);
    let editor = || {
        let open = state().editors().live();
        open.into_iter().find(|view| view.document().path() == Some(&file))
    };
    assert!(run_until(|| editor().is_some()), "{name} opens");
    let view = editor().expect("the editor of the tab");
    (file, view)
}

/// Puts `text` in the place of `file`, as another program does.
fn write(file: &Path, text: &str, mode: u32) {
    let new = file.with_extension("new");
    std::fs::write(&new, text).expect("the new file");
    std::fs::set_permissions(&new, std::fs::Permissions::from_mode(mode)).expect("its permissions");
    std::fs::rename(&new, file).expect("the new file in place");
}

fn text(view: &EditorTextView) -> String {
    view.document().text().to_string()
}

/// Whether the document of `view` and what it shows are both `wanted`.
fn holds(view: &EditorTextView, wanted: &str) -> bool {
    text(view) == wanted && view.string().to_string() == wanted
}

fn type_at(view: &EditorTextView, at: usize, text: &str) {
    view.setSelectedRange(NSRange::new(at, 0));
    // SAFETY: The inserted object is an NSString, one of the two types this method accepts.
    unsafe { view.insertText_replacementRange(&NSString::from_str(text), NSRange::new(at, 0)) };
}

fn the_last_of_several_quick_changes_shows(folder: &Path) {
    let (file, view) = open(folder, "quick.txt", "one\n", 0o644);
    for text in ["first\n", "the second\n", "and the third\n"] {
        write(&file, text, 0o644);
        ide_ui_editor::check_disk(&state());
    }
    assert!(run_until(|| holds(&view, "and the third\n")), "{:?}", text(&view));
    assert!(!view.document().is_dirty());
}

fn typing_while_the_file_is_compared_is_kept(folder: &Path) {
    let (file, view) = open(folder, "typed.txt", "one\n", 0o644);
    write(&file, "another text\n", 0o644);
    ide_ui_editor::check_disk(&state());
    type_at(&view, 0, "mine ");
    assert!(
        !run_until_for_a_while(|| !holds(&view, "mine one\n")),
        "the look that began before the typing took it away: {:?}",
        text(&view)
    );
    assert!(view.document().is_dirty());
}

/// Whether `happened` within half a second.
fn run_until_for_a_while(happened: impl Fn() -> bool) -> bool {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(500);
    run_until(|| happened() || std::time::Instant::now() >= end);
    happened()
}

fn a_read_only_text_follows_its_file_and_refuses_vim(folder: &Path) {
    let (file, view) = open(folder, "protected.txt", "one 1\n", 0o444);
    assert!(!view.isEditable());
    write(&file, "two 2\n", 0o444);
    ide_ui_editor::check_disk(&state());
    assert!(
        run_until(|| text(&view) == "two 2\n"),
        "the document takes the file's text"
    );
    assert!(holds(&view, "two 2\n"), "and so does the view: {}", view.string());
    assert!(!view.isEditable(), "which still takes no typing");

    toggle_vim(&view);
    for key in ["x", "i", "y", "x"] {
        type_at(&view, 0, key);
        assert!(holds(&view, "two 2\n"), "after {key}");
    }
    write(&file, "three 3\n", 0o644);
    ide_ui_editor::check_disk(&state());
    assert!(run_until(|| holds(&view, "three 3\n") && view.isEditable()));
    type_at(&view, 0, "x");
    assert!(
        holds(&view, "hree 3\n"),
        "Vim works on the text of the editor: {:?}",
        text(&view)
    );
    toggle_vim(&view);
}

fn toggle_vim(view: &EditorTextView) {
    let sender: Option<&objc2::runtime::AnyObject> = None;
    // SAFETY: The editor's own action, which takes its sender and returns nothing.
    let _: () = unsafe { msg_send![view, ideToggleVimMode: sender] };
}

fn a_view_that_missed_a_change_takes_the_document_anew(folder: &Path) {
    let (_, view) = open(folder, "drifted.txt", "one\n", 0o644);
    let missed = Edit {
        range_utf16: 0..0,
        text: "a line before\n".into(),
    };
    view.document_mut()
        .apply(missed)
        .expect("an edit of the document alone");
    type_at(&view, 0, "x");
    assert_eq!(
        text(&view),
        "a line before\none\n",
        "an edit of the old text stays out of the new one"
    );
    assert!(
        run_until(|| holds(&view, "a line before\none\n")),
        "the view shows the document again: {}",
        view.string()
    );
    type_at(&view, 0, "y");
    assert!(holds(&view, "ya line before\none\n"), "and typing goes on");
}

fn main() {
    let mtm = MainThreadMarker::new().expect("a test without the harness runs on the main thread");
    let _ = NSApplication::sharedApplication(mtm);
    support::install();
    let folder = ide_core::testing::scratch("editor-following");
    the_last_of_several_quick_changes_shows(&folder);
    typing_while_the_file_is_compared_is_kept(&folder);
    a_read_only_text_follows_its_file_and_refuses_vim(&folder);
    a_view_that_missed_a_change_takes_the_document_anew(&folder);
    println!("following: the file's changes, a read-only text, Vim and a view out of step");
}
