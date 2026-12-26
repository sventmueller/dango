//! The `editor-lines` scenario (E560, E561, E562): the commands of the Editor menu's "Zeilen" on a text with Windows
//! line breaks and no last one, each one undo step at every caret, a fold moving as one line, and sorting greyed out
//! without a selection; every occurrence selected at once, and none beyond the limit; and an editor that saves by
//! itself after a pause and as the keyboard leaves it.

use std::path::PathBuf;

use ide_core::settings::Settings;
use ide_ui_editor::keys::{AUTO_SAVE, AutoSave};
use ide_ui_editor::probe::folds as edit;
use objc2::runtime::Sel;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{NSApplication, NSMenuItemValidation};
use objc2_foundation::NSRange;

use super::helpers::{self, editor_in, editors, open_file, text_of, type_at};
use super::{check, finish, give_up};
use crate::editor::EditorTextView;

const SCENARIO: &str = "editor-lines";
const PROJECT: &str = "editor-lines-project";
const LINES: &str = "c\r\nd é\r\na\r\nb";
const WORDS: &str = "foo bar foo baz foo\n";
const PYTHON: &str = "def one():\n    a = 1\n    b = 2\n\ndef two():\n    c = 3\n";
const SAVED: &str = "saved\n";
/// As many places as are too many to select.
const MANY: usize = 1000;

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn send(view: &EditorTextView, action: Sel) {
    let app = NSApplication::sharedApplication(view.mtm());
    // SAFETY: An action the editor answers, sent to it with no sender, as its menu item or key sends it.
    unsafe { app.sendAction_to_from(action, Some(view), None) };
}

pub(super) fn run() {
    let many = "ab\n".repeat(MANY);
    let files = [
        ("lines.txt", LINES),
        ("fold.py", PYTHON),
        ("words.txt", WORDS),
        ("many.txt", many.as_str()),
        ("saved.txt", SAVED),
    ];
    helpers::open_project(SCENARIO, PROJECT, &files, |_| {
        helpers::wait_until(|| open_file(&root(), "lines.txt").is_some(), |_| lines());
    });
}

/// A line command at `carets`, what the text is then and where the carets are.
type Step = (&'static str, Sel, &'static [usize], &'static str, &'static [usize]);

/// Where the carets of `view` start and end.
fn selected(view: &EditorTextView) -> Vec<(usize, usize)> {
    edit::carets(view)
        .iter()
        .map(|range| (range.start, range.end))
        .collect()
}

fn lines() {
    let Some(view) = open_file(&root(), "lines.txt") else {
        return give_up(SCENARIO, "lines.txt opens in an editor");
    };
    let steps: [Step; 4] = [
        (
            "a line moves below the last one, which had no line break and gets none",
            sel!(ideMoveLinesDown:),
            &[8],
            "c\r\nd é\r\nb\r\na",
            &[11],
        ),
        (
            "a line moves above the one before it",
            sel!(ideMoveLinesUp:),
            &[9],
            "c\r\na\r\nd é\r\nb",
            &[4],
        ),
        (
            "the line of every caret is duplicated",
            sel!(ideDuplicateLines:),
            &[0, 8],
            "c\r\nc\r\nd é\r\na\r\na\r\nb",
            &[3, 14],
        ),
        (
            "a deleted line leaves its caret on the next one",
            sel!(ideDeleteLines:),
            &[4],
            "c\r\na\r\nb",
            &[4],
        ),
    ];
    for (what, action, carets, after, moved) in steps {
        edit::set_carets(&view, carets.iter().map(|at| *at..*at).collect());
        send(&view, action);
        let (text, now) = (text_of(&view), selected(&view));
        let moved: Vec<_> = moved.iter().map(|at| (*at, *at)).collect();
        send(&view, sel!(undo:));
        check(
            what,
            text == after && now == moved && text_of(&view) == LINES,
            format!("{text:?} {now:?}, undone {:?}", text_of(&view)),
        );
    }
    sorted(&view);
    helpers::picture_of(&root(), "editor-lines");
    helpers::next_turn(folded);
}

/// Sorting is greyed out at a mere caret and sorts what is selected.
fn sorted(view: &EditorTextView) {
    let Some(item) = helpers::menu_item(view.mtm(), sel!(ideSortLines:), |_| true) else {
        return check("the menu has the command that sorts lines", false, "");
    };
    view.setSelectedRange(NSRange::new(0, 0));
    let at_caret = view.validateMenuItem(&item);
    view.setSelectedRange(NSRange::new(0, 12));
    let at_lines = view.validateMenuItem(&item);
    send(view, sel!(ideSortLines:));
    let text = text_of(view);
    send(view, sel!(undo:));
    check(
        "sorting works on selected lines alone and keeps the last one without a line break",
        !at_caret && at_lines && text == "a\r\nb\r\nc\r\nd é",
        format!("at a caret {at_caret}, selected {at_lines}, {text:?}"),
    );
}

fn folded() {
    let Some(view) = open_file(&root(), "fold.py") else {
        return give_up(SCENARIO, "fold.py opens in an editor");
    };
    view.setSelectedRange(NSRange::new(3, 0));
    edit::fold_at_cursor(&view);
    send(&view, sel!(ideMoveLinesDown:));
    let (text, folds) = (text_of(&view), edit::folded(&view));
    check(
        "a fold moves with its hidden lines and stays folded",
        folds == 1 && text == "\ndef one():\n    a = 1\n    b = 2\ndef two():\n    c = 3\n",
        format!("{folds} folds, {text:?}"),
    );
    send(&view, sel!(undo:));
    helpers::next_turn(occurrences);
}

fn occurrences() {
    let (Some(words), Some(many)) = (open_file(&root(), "words.txt"), open_file(&root(), "many.txt")) else {
        return give_up(SCENARIO, "the files with repeated words open in editors");
    };
    words.setSelectedRange(NSRange::new(8, 3));
    send(&words, sel!(ideSelectAllOccurrences:));
    let mut found = selected(&words);
    found.sort_unstable();
    check(
        "every occurrence of the selection is selected at once",
        found == [(0, 3), (8, 11), (16, 19)],
        format!("{found:?}"),
    );
    many.setSelectedRange(NSRange::new(0, 2));
    send(&many, sel!(ideSelectAllOccurrences:));
    let (carets, note) = (selected(&many), ide_ui_lsp::probe::status_note(&*many));
    check(
        "a thousand occurrences leave the selection as it was, and the status bar says so",
        carets == [(0, 2)] && note.as_ref().is_some_and(|note| note.contains(&MANY.to_string())),
        format!("{} carets, {note:?}", carets.len()),
    );
    helpers::next_turn(saves_after_a_pause);
}

/// Chooses `choice` as the settings window does.
fn choose(choice: AutoSave) {
    if let Err(error) = Settings::load_user().set(&AUTO_SAVE, &choice) {
        check("saving by itself can be chosen", false, error.to_string());
    }
    crate::host::editor_settings_changed(&crate::window::app(), &[AUTO_SAVE.declared().name.to_string()]);
}

/// Whether the file and its editor hold `text`, saved; it leaves the keyboard where it is.
fn holds(text: &'static str) -> impl Fn() -> bool {
    move || {
        let saved = std::fs::read_to_string(root().join("saved.txt")).is_ok_and(|disk| disk == text);
        let view = helpers::window_of(&root()).and_then(|controller| editor_in(&controller, &root().join("saved.txt")));
        saved && view.is_some_and(|view| !view.document().is_dirty())
    }
}

fn saves_after_a_pause() {
    let Some(view) = open_file(&root(), "saved.txt") else {
        return give_up(SCENARIO, "saved.txt opens in an editor");
    };
    choose(AutoSave::AfterPause);
    type_at(&view, NSRange::new(0, 0), "once ");
    let at_once = view.document().is_dirty();
    helpers::wait_until(holds("once saved\n"), move |saved| {
        check(
            "typing that rests is saved by itself, not while it goes on",
            at_once && saved,
            format!("unsaved right after typing {at_once}, saved later {saved}"),
        );
        saves_as_the_keyboard_leaves();
    });
}

fn saves_as_the_keyboard_leaves() {
    let Some(view) = open_file(&root(), "saved.txt") else {
        return give_up(SCENARIO, "saved.txt is still open");
    };
    let Some(window) = view.window() else {
        return give_up(SCENARIO, "the editor is in a window");
    };
    choose(AutoSave::OnLeaving);
    window.makeFirstResponder(Some(&view));
    type_at(&view, NSRange::new(0, 0), "at ");
    let stays = view.document().is_dirty();
    window.makeFirstResponder(None);
    helpers::wait_until(holds("at once saved\n"), move |saved| {
        check(
            "an editor the keyboard leaves is saved by itself",
            stays && saved,
            format!("unsaved while it has the keyboard {stays}, saved later {saved}"),
        );
        choose(AutoSave::Off);
        ide_ui_editor::probe::save_all(&editors());
        finish(SCENARIO);
    });
}
