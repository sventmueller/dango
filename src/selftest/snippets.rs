//! The `snippets` scenario (E544), in a folder the user does not trust, so no language server runs, and without a
//! network: the user's own snippets and those of an installed package in the completion list, inserted as one undoable
//! step, Tab through the placeholders, their place beside a server's items, a changed file, and "Snippets bearbeiten …".

use std::path::PathBuf;

use ide_ui_lsp::probe::completion;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSAlertSecondButtonReturn, NSApplication, NSStandardKeyBindingResponding};
use objc2_foundation::NSRange;

use super::helpers::{self, text_of, type_chars, utf16_offset_of, wait_for, wait_until};
use super::{check, finish, give_up, give_up_saying, snapshot};
use crate::editor::{self, EditorTextView};
use crate::window::{self, WindowController};

const SCENARIO: &str = "snippets";
const PROJECT: &str = "snippets-project";

const MAIN: &str = "fn main() {\n    fo\n}\n";
const FILES: [(&str, &str); 2] = [("main.rs", MAIN), ("notes.md", "# Notes\n")];
/// The cursor after `fo` in `MAIN`.
const TYPED: usize = 18;

const OWN: &str = r#"{
  // The user's own, which hides the package's snippet of the same name.
  "Loop": {"prefix": "for", "body": ["for ${1:item} in ${2:list} {", "\t$0// $TM_FILENAME", "}"]},
}"#;
const INSTALLED: &str = r#"{
  "Loop": {"prefix": "for", "body": "installed"},
  "Format": {"prefix": "format", "body": "format!(\"$1\")", "description": "A string"}
}"#;
const CHANGED: &str = r#"{"Fold": {"prefix": "fold", "body": "fold(${1|0,1|})"}}"#;

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn own(file: &str) -> PathBuf {
    ide_core::paths::data_dir().join("snippets").join(file)
}

fn controller() -> Option<Retained<WindowController>> {
    window::for_project(&root())
}

fn open(file: &str) -> Option<Retained<EditorTextView>> {
    let controller = controller()?;
    let path = root().join(file);
    controller.tabs().open_file(&path);
    editor::editor_for(&controller, &path)
}

/// Sends `action` to `view` as the menu bar does.
fn send(view: &EditorTextView, action: Sel) {
    let app = NSApplication::sharedApplication(view.mtm());
    // SAFETY: An action the editor answers, sent to it with no sender, as a key equivalent sends it.
    unsafe { app.sendAction_to_from(action, Some(view), None) };
}

/// Presses `command` in `view` as the keyboard does.
fn press(view: &EditorTextView, command: Sel) {
    // SAFETY: A command of the standard key bindings, which the text view answers.
    unsafe { view.doCommandBySelector(command) };
}

fn selection(view: &EditorTextView) -> (usize, usize) {
    let range = view.selectedRange();
    (range.location, range.length)
}

/// Asks for completions in main.rs with the cursor at `at` and calls `then` with the editor once the list shows.
fn list_at(at: usize, then: impl FnOnce(Retained<EditorTextView>) + 'static) {
    let Some(view) = open("main.rs") else {
        return give_up(SCENARIO, "main.rs opens in an editor");
    };
    view.setSelectedRange(NSRange::new(at, 0));
    send(&view, sel!(ideComplete:));
    let watched = view.clone();
    wait_until(
        move || !completion::shown(&*watched).is_empty(),
        move |shows| {
            if shows {
                then(view);
            } else {
                give_up(SCENARIO, "the completion list shows the snippets");
            }
        },
    );
}

pub(crate) fn run() {
    let package = helpers::folder("snippet-package");
    let made = helpers::make_project(PROJECT, &FILES).and_then(|folder| {
        for (path, text) in [(own("rust.json"), OWN), (package.join("rust.json"), INSTALLED)] {
            std::fs::create_dir_all(path.parent().unwrap_or(&folder))?;
            std::fs::write(path, text)?;
        }
        Ok(folder)
    });
    let folder = match made {
        Ok(folder) => folder,
        Err(error) => return give_up_saying(SCENARIO, "the scenario's files are made", error.to_string()),
    };
    let Some(mtm) = MainThreadMarker::new() else { return };
    let cx = crate::window::app();
    ide_ui_lsp::use_installed_snippets(cx.lsp(), vec![package]);
    crate::probe::list_workspace_at_once(&cx, &folder);
    crate::app::open_project(&cx, mtm, folder);
    let Some(window) = controller().and_then(|c| c.window()) else {
        return give_up(SCENARIO, "the folder opens in a window");
    };
    if let Some(sheet) = window.attachedSheet() {
        window.endSheet_returnCode(&sheet, NSAlertSecondButtonReturn);
    }
    wait_until(|| open("main.rs").is_some(), |_| list_at(TYPED, undone_at_once));
}

/// The list of both files' snippets, and Undo after inserting one.
fn undone_at_once(view: Retained<EditorTextView>) {
    let shown = completion::shown(&*view);
    check(
        "without a server the list has the user's snippets and a package's, but not one of a name the user has too",
        shown == ["for", "format"],
        format!("{shown:?}"),
    );
    if let Some(panel) = completion::panel() {
        snapshot(&panel, "snippets-list");
    }
    press(&view, sel!(insertNewline:));
    let inserted = text_of(&view);
    let unit = ide_ui_editor::probe::indent_unit(&view);
    check(
        "Return inserts the user's snippet, indented as the file is, with the file's name for its variable",
        inserted == format!("fn main() {{\n    for item in list {{\n    {unit}// main.rs\n    }}\n}}\n"),
        inserted,
    );
    let sender: Option<&AnyObject> = None;
    // SAFETY: The editor answers undo:, which returns nothing, with an optional sender.
    let () = unsafe { objc2::msg_send![&*view, undo: sender] };
    check(
        "one undo takes the snippet back",
        text_of(&view) == MAIN,
        text_of(&view),
    );
    helpers::next_turn(|| list_at(TYPED, through_placeholders));
}

/// Tab from one placeholder to the next while they are typed over.
fn through_placeholders(view: Retained<EditorTextView>) {
    press(&view, sel!(insertTab:));
    let first = selection(&view);
    type_chars(&view, "x");
    press(&view, sel!(insertTab:));
    let second = selection(&view);
    let list = utf16_offset_of(&view, "list", 0).unwrap_or_default();
    press(&view, sel!(insertTab:));
    let last = selection(&view);
    let end = utf16_offset_of(&view, "// main.rs", 0).unwrap_or_default();
    check(
        "Tab goes through the placeholders, which are selected to be typed over, and ends where the snippet says",
        first == (20, 4) && second == (list, 4) && last == (end, 0) && text_of(&view).contains("for x in list {"),
        format!("{first:?} {second:?} {last:?} in {:?}", text_of(&view)),
    );
    type_chars(&view, "fo");
    let at = selection(&view).0;
    helpers::next_turn(move || list_at(at, beside_a_server));
}

/// The snippets below a server's items, and one typed exactly above them.
fn beside_a_server(view: Retained<EditorTextView>) {
    completion::join(&*view, &["xfor", "forest"]);
    let below = completion::shown(&*view);
    type_chars(&view, "r");
    let exact = completion::shown(&*view);
    check(
        "snippets stand below a server's items until their prefix is typed exactly",
        below == ["forest", "xfor", "for", "format"] && exact == ["for", "forest", "xfor", "format"],
        format!("{below:?}, then {exact:?}"),
    );
    press(&view, sel!(cancelOperation:));
    if let Err(error) = std::fs::write(own("rust.json"), CHANGED) {
        return give_up_saying(SCENARIO, "the user's file is changed", error.to_string());
    }
    press(&view, sel!(deleteBackward:));
    let at = selection(&view).0;
    helpers::next_turn(move || list_at(at, after_a_change));
}

/// The user's file changed: its snippets are the new ones, and the package's are no longer hidden.
fn after_a_change(view: Retained<EditorTextView>) {
    let shown = completion::shown(&*view);
    let accepted = completion::accept(&*view, "fold");
    check(
        "a changed file is read again, and a choice inserts its first value",
        shown == ["fold", "for", "format"] && accepted && text_of(&view).contains("fold(0)"),
        format!("{shown:?} → {:?}", text_of(&view)),
    );
    send(&view, sel!(ideEditSnippets:));
    opened(own("rust.json"), |rust| {
        check(
            "Snippets bearbeiten opens the user's file for the language of the editor",
            rust.as_deref() == Some(CHANGED),
            format!("{rust:?}"),
        );
        new_file();
    });
}

/// A language without a file yet gets one with an example.
fn new_file() {
    let Some(notes) = open("notes.md") else {
        return give_up(SCENARIO, "notes.md opens in an editor");
    };
    send(&notes, sel!(ideEditSnippets:));
    opened(own("markdown.jsonc"), |markdown| {
        check(
            "Snippets bearbeiten makes a missing file, with an example in comments",
            markdown.as_ref().is_some_and(|text| text.contains("// \"Example\"")),
            format!("{markdown:?}"),
        );
        if let Some(window) = controller().and_then(|c| c.window()) {
            snapshot(&window, "snippets-file");
        }
        // Quitting asks about unsaved text.
        ide_ui_editor::probe::save_all();
        finish(SCENARIO);
    });
}

/// Calls `then` with the text of the editor of `path` once the app opened one, or with none.
fn opened(path: PathBuf, then: impl FnOnce(Option<String>) + 'static) {
    wait_for(
        move || editor::editor_for(&*controller()?, &path).map(|view| text_of(&view)),
        then,
    );
}
