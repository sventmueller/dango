//! A hunk of a review as an editable excerpt (E368): an editor of the file whose edits stay within the hunk's lines
//! while the lines move with what is typed; a second copy of the file takes no edits while the first holds unsaved
//! ones, a save tells the review, and the unsaved changes of an excerpt that closes go to the file's tab. Excerpts are
//! AppKit views, made on the main thread alone, which the test harness never runs a test on, so this test has a
//! `main` of its own.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

mod support;

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use ide_core::LockIgnoringPoison;
use ide_ui_common::workspace_host::Workspace;
use ide_ui_editor::EditorTextView;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSScrollView, NSTextInputClient, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_core_foundation::{CFRunLoop, kCFRunLoopDefaultMode};
use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize, NSString};
use support::{STUB, WORKSPACE, state};

const TEXT: &str = "one\ntwo\nthree\nfour\nfive\n";
/// `TEXT` after the typing within the excerpt of its second and third line.
const TYPED: &str = "one\nx\ntwo\nythree\nfour\nfive\n";

/// Runs the main run loop, which takes the answers of the read and write lanes and the first frame, until `done`
/// holds, for at most ten seconds; whether it does.
fn run_until(done: impl Fn() -> bool) -> bool {
    // SAFETY: Reading a constant CoreFoundation exports.
    let mode = unsafe { kCFRunLoopDefaultMode };
    for _ in 0..200 {
        CFRunLoop::run_in_mode(mode, 0.05, false);
        if done() {
            return true;
        }
    }
    false
}

/// The editor in the excerpt `view`, once its file was read.
fn editor_of(view: &NSView) -> Option<Retained<EditorTextView>> {
    let scroll = view.downcast_ref::<NSScrollView>()?;
    scroll.documentView()?.downcast::<EditorTextView>().ok()
}

fn text(view: &EditorTextView) -> String {
    view.document().text().to_string()
}

/// Types `text` at `at`, in UTF-16 units, as a key typed with the cursor there does.
fn type_at(view: &EditorTextView, at: usize, text: &str) {
    view.setSelectedRange(NSRange::new(at, 0));
    // SAFETY: The inserted object is an NSString, one of the two types this method accepts.
    unsafe { view.insertText_replacementRange(&NSString::from_str(text), NSRange::new(at, 0)) };
}

/// The excerpt of `lines` of `path`, in a window of its own as a review shows it, with its editor once the file was
/// read.
fn shown(
    mtm: MainThreadMarker,
    workspace: &Workspace,
    path: &Path,
    lines: std::ops::Range<usize>,
) -> (Retained<NSWindow>, Retained<NSView>, Retained<EditorTextView>) {
    let excerpt =
        ide_ui_editor::excerpt(&state(), workspace, path, lines, 13.0).expect("a file that reads makes an excerpt");
    assert!(excerpt.height > 0.0, "the excerpt stands as tall as its lines");
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(600.0, 300.0));
    // SAFETY: NSWindow's designated initializer on a newly allocated window.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setContentView(Some(&excerpt.view));
    let view = excerpt.view.clone();
    assert!(
        run_until(|| editor_of(&view).is_some()),
        "the excerpt gets its editor once the file is read"
    );
    let editor = editor_of(&excerpt.view).expect("the excerpt's editor");
    (window, excerpt.view, editor)
}

/// Typing goes into the excerpt's lines only, which grow with a line typed within.
fn edits_stay_within(editor: &EditorTextView) {
    type_at(editor, 0, "x");
    assert_eq!(text(editor), TEXT, "the line above the hunk takes no typing");
    type_at(editor, 4, "x");
    type_at(editor, 5, "\n");
    type_at(editor, 10, "y");
    type_at(editor, 17, "z");
    assert_eq!(
        text(editor),
        TYPED,
        "the hunk's lines take typing, a new line among them makes room for the last, and the line below stays out"
    );
    assert!(editor.document().is_dirty());
}

/// A second excerpt of the file, made before the first took typing, takes none while the first holds it unsaved, and
/// closes at once.
fn second_copy(workspace: &Workspace, file: &Path, second: &NSView, copy: &EditorTextView) {
    type_at(copy, 19, "q");
    assert_eq!(
        text(copy),
        TEXT,
        "a copy of the file takes no typing while another holds unsaved changes"
    );
    assert!(
        ide_ui_editor::excerpt(&state(), workspace, file, 1..2, 13.0).is_none(),
        "a file with unsaved changes gets no further excerpt"
    );
    let answer = Rc::new(Cell::new(None));
    let heard = Rc::clone(&answer);
    ide_ui_editor::excerpt_closing(second, Box::new(move |may| heard.set(Some(may))));
    assert_eq!(
        answer.get(),
        Some(true),
        "an excerpt without unsaved changes may close at once"
    );
    let before = state().editors().live().len();
    ide_ui_editor::excerpt_closed(second);
    ide_ui_editor::excerpt_closed(second);
    assert_eq!(
        state().editors().live().len() + 1,
        before,
        "the closed excerpt leaves the editors, once"
    );
}

/// Saving the excerpt writes its file and tells whom the review named.
fn saved(folder: &Path, file: &Path, excerpt: &NSView, editor: &EditorTextView) {
    let told = Rc::new(Cell::new(false));
    let tell = Rc::clone(&told);
    ide_ui_editor::on_excerpt_saved(excerpt, Box::new(move || tell.set(true)));
    let wrote = Rc::new(Cell::new(None));
    let heard = Rc::clone(&wrote);
    ide_ui_editor::save_below(&state(), folder, Box::new(move |all| heard.set(Some(all))));
    assert!(
        run_until(|| wrote.get().is_some() && told.get()),
        "the save ends and the review hears of it"
    );
    assert_eq!(wrote.get(), Some(true));
    assert_eq!(std::fs::read_to_string(file).expect("the saved file"), TYPED);
    assert!(!editor.document().is_dirty());
}

/// Another copy of the file, left without changes, takes what a save of the excerpt wrote without anyone reporting it.
fn copy_follows(copy: &EditorTextView) {
    assert!(
        run_until(|| text(copy) == TYPED && copy.string().to_string() == TYPED),
        "the other copy holds the saved text, in its document and on screen"
    );
    assert!(!copy.document().is_dirty());
}

/// The unsaved changes of an excerpt that closes go to the file's tab, which opens for them.
fn closed_with_changes(file: &Path, excerpt: &NSView, editor: &EditorTextView) {
    type_at(editor, 4, "w");
    let unsaved = text(editor);
    ide_ui_editor::excerpt_closed(excerpt);
    let in_tab = || {
        let open = state().editors().live();
        open.iter()
            .any(|view| view.document().path() == Some(file) && view.document().is_dirty() && text(view) == unsaved)
    };
    assert!(run_until(in_tab), "the file's tab holds the excerpt's unsaved changes");
    let tabs = STUB.tabs.lock_ignoring_poison();
    assert!(
        !tabs.open.is_empty() && tabs.closed.is_empty(),
        "the file opened in a tab"
    );
}

fn main() {
    let mtm = MainThreadMarker::new().expect("a test without the harness runs on the main thread");
    let _ = NSApplication::sharedApplication(mtm);
    support::install();
    let scratch = ide_core::testing::scratch("editor-excerpt");
    std::fs::create_dir_all(scratch.join("real")).expect("the project's folder");
    let file = scratch.join("real/a.txt");
    std::fs::write(&file, TEXT).expect("the file");
    std::os::unix::fs::symlink(scratch.join("real"), scratch.join("linked")).expect("a link to the folder");
    let workspace = Workspace::new(WORKSPACE);

    let (_first_window, first, editor) = shown(mtm, &workspace, &file, 2..4);
    let (_second_window, second, copy) = shown(mtm, &workspace, &scratch.join("linked/a.txt"), 5..6);
    assert_eq!(
        copy.document().path(),
        Some(file.as_path()),
        "an excerpt of a file an editor holds by another name takes that editor's"
    );
    let (_third_window, third, follower) = shown(mtm, &workspace, &file, 5..6);
    edits_stay_within(&editor);
    second_copy(&workspace, &file, &second, &copy);
    saved(&scratch, &file, &first, &editor);
    copy_follows(&follower);
    ide_ui_editor::excerpt_closed(&third);
    closed_with_changes(&file, &first, &editor);
    println!("excerpt: edits stay within the hunk, one copy at a time holds changes, and none are lost on closing");
}
