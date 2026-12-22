//! The `editor-extras` scenario's whitespace shown from the View menu; indentation from `.editorconfig` or the lines,
//! changed from the status bar; and what a save tidies, the line break of a new file and the warning about another
//! charset.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, msg_send};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
use objc2_foundation::NSRange;
use splat_i18n::{t, tf};

use super::{LIB, SCENARIO, picture, project_window, root, save_and_commit, view};
use crate::editor::EditorTextView;
use crate::selftest::helpers;
use crate::selftest::{check, give_up};

fn find_item(menu: &NSMenu, action: objc2::runtime::Sel) -> Option<Retained<NSMenuItem>> {
    menu.itemArray().iter().find_map(|item| {
        if item.action() == Some(action) {
            return Some(item.clone());
        }
        item.submenu().and_then(|sub| find_item(&sub, action))
    })
}

/// Whitespace shown through the View menu's action, with its check mark; ⌥⌘I belongs to the inspector (E94, E101).
pub(super) fn whitespace(view: &EditorTextView) {
    let mtm = view.mtm();
    let item = NSApplication::sharedApplication(mtm)
        .mainMenu()
        .and_then(|m| find_item(&m, objc2::sel!(ideToggleWhitespace:)));
    let shortcut = item
        .as_ref()
        .map(|i| (i.title().to_string(), i.keyEquivalent().to_string()));
    check(
        "the View menu shows whitespace, without the inspector's ⌥⌘I",
        shortcut
            .as_ref()
            .is_some_and(|(title, key)| title == t("Leerzeichen anzeigen") && key.is_empty()),
        format!("{shortcut:?}"),
    );
    let was = ide_ui_editor::probe::whitespace_visible(view);
    // SAFETY: The action the menu item sends, which takes the sender, here none.
    let _: () = unsafe { msg_send![view, ideToggleWhitespace: Option::<&AnyObject>::None] };
    let checked = item.as_ref().is_some_and(|item| {
        // SAFETY: The method AppKit calls to validate a menu item, with that item.
        let _: bool = unsafe { msg_send![view, validateMenuItem: &**item] };
        item.state() == objc2_app_kit::NSControlStateValueOn
    });
    check(
        "the menu item shows whitespace in the editor and gets its check mark",
        !was && ide_ui_editor::probe::whitespace_visible(view) && checked,
        format!(
            "before {was}, after {}, checked {checked}",
            ide_ui_editor::probe::whitespace_visible(view)
        ),
    );
    when_drawn(|| {
        picture("extras-whitespace");
        save_and_commit();
    });
}

fn shown(file: &str) -> (String, Option<String>) {
    view(file)
        .map(|v| ide_ui_editor::probe::indent_shown(&v))
        .unwrap_or_default()
}

/// Indentation guessed from the lines or taken from `.editorconfig`, and changed through the status bar's menu.
pub(super) fn indentation() {
    let tabs = shown("tabs.go");
    check(
        "a file indented with tabs says so in the status bar",
        tabs.0 == tf("Tabs: {}", &["4"]),
        format!("{tabs:?}"),
    );
    let two = shown("two.yaml");
    check(
        "a file indented by two spaces says so",
        two.0 == tf("Leerzeichen: {}", &["2"]),
        format!("{two:?}"),
    );
    let python = shown("script.py");
    check(
        ".editorconfig wins over the lines",
        python.0 == tf("Leerzeichen: {}", &["3"]),
        format!("{python:?}"),
    );
    let Some(view) = view("script.py") else {
        return give_up(SCENARIO, "script.py opens in an editor");
    };
    let end = view.document().text().len_utf16();
    view.setSelectedRange(NSRange::new(end, 0));
    // SAFETY: The action Tab sends, which takes the sender, here none.
    let _: () = unsafe { msg_send![&*view, insertTab: Option::<&AnyObject>::None] };
    let typed = view.document().text().to_string();
    check(
        "Tab inserts the configured spaces",
        typed.ends_with("pass\n   "),
        format!("{typed:?}"),
    );
    let interval = |v: &EditorTextView| v.defaultParagraphStyle().map_or(0.0, |s| s.defaultTabInterval());
    let narrow = interval(&view);
    choose(&view, 1);
    choose(&view, 108);
    let wide = interval(&view);
    let after = shown("script.py");
    check(
        "the status bar's menu switches the file to tabs eight columns wide",
        after.0 == tf("Tabs: {}", &["8"]) && ide_ui_editor::probe::indent_unit(&view) == "\t" && wide > narrow * 2.4,
        format!("{after:?}, tab {narrow:.1} → {wide:.1}"),
    );
    when_drawn(|| {
        picture("extras-indentation");
        tidy();
    });
}

/// Sends what an entry of the indentation menu sends.
fn choose(view: &EditorTextView, tag: isize) {
    let item = crate::util::tagged(view.mtm(), "", objc2::sel!(ideSetIndent:), "", tag);
    // SAFETY: The action the menu's entries send, with such an entry as the sender.
    let _: () = unsafe { msg_send![view, ideSetIndent: &*item] };
}

/// A save trims line ends and adds the last break; a file with no break yet gets the configured one.
fn tidy() {
    let Some(controller) = project_window() else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    controller.open_file(&root().join("notes.txt"));
    let Some(notes) = view("notes.txt") else {
        return give_up(SCENARIO, "notes.txt opens in an editor");
    };
    let warning = ide_ui_editor::probe::indent_shown(&notes).1;
    check(
        "a charset other than .editorconfig asks for is pointed out",
        warning.as_deref() == Some(tf("Zeichensatz laut .editorconfig: {}", &["utf-8-bom"]).as_str()),
        format!("{warning:?}"),
    );
    let end = notes.document().text().len_utf16();
    notes.setSelectedRange(NSRange::new(end, 0));
    ide_ui_editor::probe::type_text(&notes, "second line   ");
    picture("extras-charset");
    // Saved in the same turn of the run loop as the typing, as a busy main thread runs ⌘S.
    ide_ui_editor::probe::save_view(&notes);
    let disk = std::fs::read_to_string(root().join("notes.txt")).unwrap_or_default();
    check(
        "saving trims whitespace at line ends and adds the last line break",
        disk == "line one\nsecond line\n",
        format!("{disk:?}"),
    );
    let undone = notes.undoManager().map(|undo| {
        undo.undo();
        let text = notes.document().text().to_string();
        undo.redo();
        text
    });
    check(
        "one undo takes the tidying back",
        undone.as_deref() == Some("line one\nsecond line   "),
        format!("{undone:?}"),
    );
    if let Some(controller) = project_window() {
        controller.open_file(&root().join("fresh.txt"));
    }
    let Some(fresh) = view("fresh.txt") else {
        return give_up(SCENARIO, "fresh.txt opens in an editor");
    };
    ide_ui_editor::probe::type_text(&fresh, "a");
    ide_ui_editor::probe::type_newline(&fresh);
    ide_ui_editor::probe::type_text(&fresh, "b");
    let text = fresh.document().text().to_string();
    check(
        "a new line in a file without breaks gets the configured break",
        text == "a\r\nb",
        format!("{text:?}"),
    );
    done();
}

fn done() {
    if let Some(view) = view(LIB) {
        // SAFETY: The action the menu item sends, which takes the sender, here none.
        let _: () = unsafe { msg_send![&*view, ideToggleWhitespace: Option::<&AnyObject>::None] };
    }
    let saved = ide_ui_editor::probe::save_all();
    check(
        "every editor is saved before quitting",
        saved,
        format!("{} unsaved", ide_ui_editor::probe::dirty_count()),
    );
    super::staged::start();
}

/// Runs `then` once the project's window drew what the step changed.
fn when_drawn(then: impl FnOnce() + 'static) {
    match project_window().and_then(|c| c.window()) {
        Some(window) => helpers::wait_drawn(&window, then),
        None => then(),
    }
}
