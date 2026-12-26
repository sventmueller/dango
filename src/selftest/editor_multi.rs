//! The `editor-multi` scenario, without a network or a language server: several carets typing, deleting, indenting and
//! pasting as one undoable step each, the next occurrence, a column block, Esc; then folds by indentation hiding their
//! lines, unfolding by an edit, by the placeholder and all at once.

use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::sel;
use objc2_app_kit::NSStandardKeyBindingResponding;
use objc2_foundation::{NSPoint, NSRange};

use super::helpers::text_of as text;
use super::helpers::type_chars as type_str;
use super::{check, finish, give_up, helpers};
use crate::editor::EditorTextView;
use crate::selftest::helpers::{editor_in, editors};
use crate::window::{self, WindowController};
use ide_ui_editor::probe::folds as edit;

const SCENARIO: &str = "editor-multi";
const PROJECT: &str = "multi-project";

const LINES: &str = "alpha\nbeta\ngamma\n";
const BLOCKS: &str = "if a {}\nif b {}\n";
const WORDS: &str = "foo bar foo baz foo\n";
const PYTHON: &str = "def one():\n    a = 1\n    b = 2\n\ndef two():\n    c = 3\n";
const NOTE: &str = "one\n";

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn project_window() -> Option<Retained<WindowController>> {
    window::for_project(&root())
}

fn open(file: &str) -> Option<Retained<EditorTextView>> {
    let controller = project_window()?;
    let path = root().join(file);
    controller.tabs().open_file(&path);
    editor_in(&controller, &path)
}

fn command(view: &EditorTextView, command: objc2::runtime::Sel) {
    // SAFETY: A command of the standard key bindings, which the text view answers.
    unsafe { view.doCommandBySelector(command) };
}

/// Undoes and redoes as the Edit menu does, through the view, which first closes what was typed at several carets.
fn undo_redo(view: &EditorTextView) -> String {
    let sender: Option<&objc2::runtime::AnyObject> = None;
    // SAFETY: The editor answers undo: and redo:, which return nothing, with an optional sender.
    let () = unsafe { objc2::msg_send![view, undo: sender] };
    let undone = text(view);
    // SAFETY: As above.
    let () = unsafe { objc2::msg_send![view, redo: sender] };
    undone
}

pub(crate) fn run() {
    let files = [
        ("lines.txt", LINES),
        ("blocks.txt", BLOCKS),
        ("words.txt", WORDS),
        ("fold.py", PYTHON),
        ("note.txt", NOTE),
    ];
    helpers::open_project(SCENARIO, PROJECT, &files, |_| {
        helpers::wait_until(|| open("lines.txt").is_some(), |_| carets_type_and_delete());
    });
}

/// Two carets on one line of the numbered lines: ⌘⌫ takes the text before the later one, ⇧⇥ one level of the line.
fn shared_line(view: &EditorTextView) {
    edit::set_carets(view, vec![2..2, 4..4]);
    command(view, sel!(deleteToBeginningOfLine:));
    let deleted = text(view);
    let undone = undo_redo(view);
    check(
        "⌘⌫ at two carets of a line leaves what is behind the later one",
        deleted == "ha\n2beta\n3gamma\n" && undone == "1alpha\n2beta\n3gamma\n",
        format!("{deleted:?} {undone:?}"),
    );
    // SAFETY: The editor answers undo:, which returns nothing, with an optional sender.
    let () = unsafe { objc2::msg_send![view, undo: Option::<&objc2::runtime::AnyObject>::None] };
    helpers::next_turn(shared_line_outdented);
}

fn shared_line_outdented() {
    let Some(view) = open("lines.txt") else {
        return give_up(SCENARIO, "lines.txt opens");
    };
    let view = &*view;
    edit::set_carets(view, vec![0..0, 7..7, 13..13]);
    edit::paste_text(view, "        ");
    edit::set_carets(view, vec![9..9, 11..11]);
    command(view, sel!(insertBacktab:));
    let (outdented, carets) = (text(view), edit::carets(view));
    check(
        "⇧⇥ at two carets of a line takes one level from it",
        outdented == "    1alpha\n        2beta\n        3gamma\n" && carets == [5..5, 7..7],
        format!("{outdented:?} {carets:?}"),
    );
    helpers::next_turn(|| {
        if let Some(view) = open("lines.txt") {
            for _ in 0..2 {
                // SAFETY: As above.
                let () = unsafe { objc2::msg_send![&*view, undo: Option::<&objc2::runtime::AnyObject>::None] };
            }
        }
        helpers::next_turn(indent_and_paste);
    });
}

fn carets_type_and_delete() {
    let Some(view) = open("lines.txt") else {
        return give_up(SCENARIO, "the file opens");
    };
    view.setSelectedRange(NSRange::new(0, 0));
    edit::add_vertical(&view, false);
    edit::add_vertical(&view, false);
    let carets = edit::carets(&view);
    check(
        "⌃⇧↓ adds carets below at the same column",
        carets == [0..0, 6..6, 11..11],
        format!("{carets:?}"),
    );
    type_str(&view, "xy");
    let typed = edit::carets(&view);
    check(
        "typing goes to every caret",
        text(&view) == "xyalpha\nxybeta\nxygamma\n",
        text(&view),
    );
    check(
        "one undo takes back all that was typed, everywhere",
        undo_redo(&view) == LINES,
        "",
    );
    edit::set_carets(&view, typed);
    command(&view, sel!(deleteBackward:));
    command(&view, sel!(deleteBackward:));
    check(
        "deleting backwards works at every caret",
        text(&view) == LINES,
        format!("{:?} {:?}", text(&view), edit::carets(&view)),
    );
    edit::paste_text(&view, "1\n2\n3\n");
    check(
        "pasting as many lines as carets gives each caret its line",
        text(&view) == "1alpha\n2beta\n3gamma\n",
        text(&view),
    );
    check("the paste is one undo step", undo_redo(&view) == LINES, "");
    edit::set_carets(&view, vec![1..3, 8..10]);
    check(
        "the selections are copied one per line",
        edit::copied(&view).as_deref() == Some("al\nbe"),
        edit::copied(&view).unwrap_or_default(),
    );
    helpers::picture_of(&root(), "editor-multi-carets");
    command(&view, sel!(cancelOperation:));
    check(
        "Esc leaves one caret",
        edit::carets(&view).len() == 1,
        format!("{:?}", edit::carets(&view)),
    );
    shared_line(&view);
}

fn indent_and_paste() {
    let Some(view) = open("blocks.txt") else {
        return give_up(SCENARIO, "blocks.txt opens");
    };
    edit::set_carets(&view, vec![6..6, 14..14]);
    command(&view, sel!(insertNewline:));
    check(
        "a new line between braces is indented at every caret",
        text(&view) == "if a {\n    \n}\nif b {\n    \n}\n",
        text(&view),
    );
    let Some(lines) = open("lines.txt") else {
        return give_up(SCENARIO, "lines.txt opens");
    };
    let left = column_point(&lines, 1);
    let right = column_point(&lines, 16);
    if let (Some(left), Some(right)) = (left, right) {
        edit::column(&lines, left, right);
    }
    let block = edit::carets(&lines);
    type_str(&lines, "Z");
    check(
        "a column block selects the same columns on each line, and typing replaces them",
        block == [1..3, 8..10, 14..16] && text(&lines) == "1Zpha\n2Zta\n3Zmma\n",
        format!("{block:?} → {}", text(&lines).replace('\n', "|")),
    );
    let Some(words) = open("words.txt") else {
        return give_up(SCENARIO, "words.txt opens");
    };
    words.setSelectedRange(NSRange::new(0, 3));
    edit::add_next_occurrence(&words);
    edit::add_next_occurrence(&words);
    let found = edit::carets(&words);
    type_str(&words, "qux");
    check(
        "⌘D adds the next occurrences, and typing replaces each",
        found == [0..3, 8..11, 16..19] && text(&words) == "qux bar qux baz qux\n",
        format!("{found:?} → {:?} → {:?}", text(&words), edit::carets(&words)),
    );
    helpers::next_turn(folds);
}

/// The point of the given offset's caret in `view`, at the middle of its line.
fn column_point(view: &EditorTextView, offset: usize) -> Option<NSPoint> {
    let rect = ide_ui_lsp::rect_of(view, offset..offset)?;
    Some(NSPoint::new(rect.origin.x, rect.origin.y + rect.size.height / 2.0))
}

fn folds() {
    let Some(view) = open("fold.py") else {
        return give_up(SCENARIO, "fold.py opens");
    };
    view.setSelectedRange(NSRange::new(3, 0));
    edit::fold_at_cursor(&view);
    let shown = edit::laid_out_lines(&view);
    check(
        "folding by indentation hides the block's lines",
        edit::folded(&view) == 1 && !shown.contains(&1) && !shown.contains(&2) && shown.contains(&3),
        format!("{shown:?}"),
    );
    check(
        "the folded line shows a triangle and a placeholder",
        edit::gutter(&view).get(0) == Some(true) && edit::placeholders(&view).len() == 1,
        format!("{:?}", edit::gutter(&view)),
    );
    helpers::picture_of(&root(), "editor-multi-folded");
    let Some((rect, _)) = edit::placeholders(&view).first().cloned() else {
        return give_up(SCENARIO, "the folded line shows a placeholder");
    };
    let center = NSPoint::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    );
    check(
        "a click on the placeholder unfolds",
        edit::click_fold(&view, center) && edit::folded(&view) == 0,
        "",
    );
    edit::fold_all(&view);
    check("fold all folds both blocks", edit::folded(&view) == 2, "");
    let inside = text(&view)
        .find("c = 3")
        .map(|b| text(&view)[..b].encode_utf16().count());
    if let Some(inside) = inside {
        ide_ui_lsp::apply_text_edits(&*view, vec![(inside..inside, "x".into())]);
    }
    helpers::wait_until(
        || open("fold.py").is_some_and(|view| edit::folded(&view) == 1),
        |_| unfolded_by_edit(),
    );
}

fn unfolded_by_edit() {
    let Some(view) = open("fold.py") else {
        return give_up(SCENARIO, "fold.py opens");
    };
    let shown = edit::laid_out_lines(&view);
    check(
        "an edit inside a fold unfolds it",
        edit::folded(&view) == 1 && shown.contains(&5),
        format!("{shown:?}"),
    );
    edit::unfold_all(&view);
    let shown = edit::laid_out_lines(&view);
    check(
        "unfold all shows every line",
        (0..6).all(|line| shown.contains(&line)),
        format!("{shown:?}"),
    );
    helpers::next_turn(edit_after_typing);
}

/// A server's edit in the same turn of the run loop as the typing before it, while AppKit's group for the turn is
/// still open.
fn edit_after_typing() {
    let Some(view) = open("note.txt") else {
        return give_up(SCENARIO, "note.txt opens");
    };
    view.setSelectedRange(NSRange::new(3, 0));
    ide_ui_editor::probe::type_text(&view, "!");
    let open = view.undoManager().map(|undo| undo.groupingLevel());
    ide_ui_lsp::apply_text_edits(&*view, vec![(0..0, "// ".into())]);
    let edited = text(&view);
    let first = view.undoManager().map(|undo| {
        undo.undo();
        let after_one = text(&view);
        undo.undo();
        (after_one, text(&view))
    });
    check(
        "an edit right after typing is an undo step of its own",
        open == Some(1) && edited == "// one!\n" && first == Some(("one!\n".into(), NOTE.into())),
        format!("group level after typing {open:?}; {edited:?} → {first:?}"),
    );
    ide_ui_editor::probe::save_all(&editors());
    finish(SCENARIO);
}
