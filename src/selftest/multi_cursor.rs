//! The `multi-cursor` scenario (E234): three carets added by ⌥-click on lines with an emoji of several code points, an
//! `é` of a letter and a combining accent, and tabs before them; typing, deleting and undo at every caret, what is
//! typed in a row one step; a caret added above that keeps to whole characters, and one added below on the same
//! wrapped line; three lines pasted onto three carets, one of them far into a wrapped line, and taken back with one
//! undo; Esc; an accent typed with a dead key and one chosen from the menu of a held key at every caret.

use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSStandardKeyBindingResponding, NSTextInputClient};
use objc2_foundation::{NSNotFound, NSPoint, NSRange};

use super::helpers::{self, utf16_len};
use super::{check, finish, give_up, snapshot};
use crate::editor::{self, EditorTextView, selftest as edit};
use crate::util::ns;
use crate::window::{self, WindowController};

const SCENARIO: &str = "multi-cursor";
const PROJECT: &str = "multi-cursor-project";

const FAMILY: &str = "\u{1F469}\u{200D}\u{1F469}\u{200D}\u{1F467}";
const ACCENTS: &str = "e1\ne2\ne3\n";

/// Three lines with a caret's place before `A`, `B` and `C`, then an emoji line above a plain one.
fn unicode() -> String {
    format!("{FAMILY} e\u{301}\tA\nplain\tB\n\tC\n{FAMILY}{FAMILY} x\nabcdefghijkl\n")
}

/// A short line, one of 600 characters that wraps, and another short one.
fn wrapped() -> String {
    let long: String = "lorem ipsum dolor sit amet ".repeat(23).chars().take(600).collect();
    format!("short\n{long}\ntail\n")
}

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn controller() -> Option<Retained<WindowController>> {
    window::for_project(&root())
}

fn open(file: &str) -> Option<Retained<EditorTextView>> {
    let controller = controller()?;
    let path = root().join(file);
    controller.open_file(&path);
    editor::editor_for(&controller, &path)
}

fn text(view: &EditorTextView) -> String {
    view.document().text().to_string()
}

/// The UTF-16 offset of the first `needle` in `haystack`.
fn offset(haystack: &str, needle: &str) -> usize {
    haystack.find(needle).map_or(0, |at| utf16_len(&haystack[..at]))
}

fn command(view: &EditorTextView, command: objc2::runtime::Sel) {
    let text_view: &objc2_app_kit::NSTextView = view;
    // SAFETY: A command of the standard key bindings, which the text view answers.
    unsafe { NSStandardKeyBindingResponding::doCommandBySelector(text_view, command) };
}

fn type_str(view: &EditorTextView, s: &str) {
    for c in s.chars() {
        editor::type_text(view, &c.to_string());
    }
}

/// Undoes as the Edit menu does, through the view, which first closes what was typed at several carets.
fn undo(view: &EditorTextView) {
    let sender: Option<&objc2::runtime::AnyObject> = None;
    // SAFETY: The editor answers undo:, which returns nothing, with an optional sender.
    let () = unsafe { objc2::msg_send![view, undo: sender] };
}

fn redo(view: &EditorTextView) {
    let sender: Option<&objc2::runtime::AnyObject> = None;
    // SAFETY: The editor answers redo:, which returns nothing, with an optional sender.
    let () = unsafe { objc2::msg_send![view, redo: sender] };
}

pub(crate) fn run() {
    let (unicode, wrapped) = (unicode(), wrapped());
    let files = [
        ("unicode.txt", unicode.as_str()),
        ("wrapped.txt", wrapped.as_str()),
        ("dead-key.txt", ACCENTS),
        ("held-key.txt", ACCENTS),
    ];
    helpers::open_project(SCENARIO, PROJECT, &files, |_| {
        helpers::wait_until(|| open("unicode.txt").is_some(), |_| clicked_carets());
    });
}

/// An ⌥-press and release at the left edge of the character at UTF-16 offset `at`, as the mouse sends them.
fn option_click(view: &EditorTextView, at: usize) {
    let Some(rect) = ide_ui_lsp::rect_of(view, at..at + 1) else {
        return;
    };
    let point = NSPoint::new(rect.origin.x + 1.0, rect.origin.y + rect.size.height / 2.0);
    let event = |kind| {
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,
            view.convertPoint_toView(point, None),
            NSEventModifierFlags::Option,
            0.0,
            view.window().map_or(0, |w| w.windowNumber()),
            None,
            0,
            1,
            0.0,
        )
    };
    let app = objc2_app_kit::NSApplication::sharedApplication(view.mtm());
    if let Some(up) = event(NSEventType::LeftMouseUp) {
        app.postEvent_atStart(&up, false);
    }
    if let Some(down) = event(NSEventType::LeftMouseDown) {
        // SAFETY: The view's handler of a mouse press, given one in its window, as AppKit sends it.
        let _: () = unsafe { objc2::msg_send![view, mouseDown: &*down] };
    }
}

fn clicked_carets() {
    let Some(view) = open("unicode.txt") else {
        return give_up(SCENARIO, "unicode.txt opens in an editor");
    };
    let original = unicode();
    let (a, b, c) = (offset(&original, "A"), offset(&original, "B"), offset(&original, "C"));
    view.setSelectedRange(NSRange::new(a, 0));
    option_click(&view, b);
    option_click(&view, c);
    let carets = edit::carets(&view);
    check(
        "⌥-click adds carets after an emoji, an accent of its own and tabs",
        carets == [a..a, b..b, c..c],
        format!("{carets:?}, expected {:?}", [a, b, c]),
    );
    if let Some(window) = view.window() {
        snapshot(&window, "multi-cursor-unicode");
    }
    type_str(&view, "ab");
    let typed = text(&view);
    let after = edit::carets(&view);
    check(
        "typing goes in at every caret, each after the same characters",
        typed == original.replace('A', "abA").replace('B', "abB").replace('C', "abC")
            && after == [a + 2..a + 2, b + 4..b + 4, c + 6..c + 6],
        format!("{typed:?} {after:?}"),
    );
    // TextKit keeps a laid-out range past the text's end when typing undo runs in the turn of several typed keys,
    // which the Edit menu's undo, an event of its own after the window drew, never does.
    let Some(window) = view.window() else {
        return give_up(SCENARIO, "the editor is in a window");
    };
    helpers::wait_drawn(&window, move || undo_typed(&view, &original, after));
}

fn undo_typed(view: &EditorTextView, original: &str, after: Vec<std::ops::Range<usize>>) {
    undo(view);
    let undone = text(view);
    check(
        "one undo takes what was typed in a row back at every caret",
        undone == original,
        format!("{undone:?}"),
    );
    redo(view);
    edit::set_carets(view, after);
    command(view, sel!(deleteBackward:));
    command(view, sel!(deleteBackward:));
    check(
        "deleting backwards takes the typed text out at every caret and nothing before it",
        text(view) == original,
        format!("{:?} {:?}", text(view), edit::carets(view)),
    );
    helpers::next_turn(caret_above_an_emoji);
}

/// The same UTF-16 column on the line above would fall inside the first emoji.
fn caret_above_an_emoji() {
    let Some(view) = open("unicode.txt") else { return };
    let original = unicode();
    let plain = offset(&original, "abcdefghijkl");
    let emoji_line = offset(&original, &format!("{FAMILY}{FAMILY}"));
    view.setSelectedRange(NSRange::new(plain + 3, 0));
    edit::add_vertical(&view, true);
    let carets = edit::carets(&view);
    let added = carets.first().map_or(usize::MAX, |r| r.start);
    let string = view.string();
    let whole = added < plain && string.rangeOfComposedCharacterSequenceAtIndex(added).location == added;
    type_str(&view, "Z");
    let typed = text(&view);
    let line = typed.lines().nth(3).unwrap_or_default().to_string();
    check(
        "a caret added above lands between whole characters of an emoji line, and typing there keeps the emoji",
        carets.len() == 2 && added >= emoji_line && whole && line.replacen('Z', "", 1) == format!("{FAMILY}{FAMILY} x"),
        format!("{carets:?}, line {line:?}"),
    );
    undo(&view);
    edit::set_carets(&view, std::iter::once(0..0).collect());
    helpers::next_turn(wrapped_line);
}

fn wrapped_line() {
    let Some(view) = open("wrapped.txt") else {
        return give_up(SCENARIO, "wrapped.txt opens in an editor");
    };
    if !editor::wraps(&view) {
        editor::toggle_wrap(&view);
    }
    let original = wrapped();
    let long = offset(&original, "lorem");
    let line_end = long + 600;
    view.setSelectedRange(NSRange::new(long + 10, 0));
    edit::add_vertical(&view, false);
    let below = edit::carets(&view);
    check(
        "a caret added below a wrapped line's first row lands on its next row",
        editor::wraps(&view) && below.len() == 2 && below[1].start > long + 10 && below[1].end < line_end,
        format!("{below:?}, the line from {long} to {line_end}"),
    );
    let (short, tail) = (2, offset(&original, "tail") + 2);
    edit::set_carets(&view, vec![short..short, tail..tail, long + 500..long + 500]);
    edit::paste_text(&view, "1\n2\n3\n");
    let pasted = text(&view);
    let mut expected = original.clone();
    for (at, piece) in [(tail, "3"), (long + 500, "2"), (short, "1")] {
        expected.insert_str(byte_at(&original, at), piece);
    }
    check(
        "three lines pasted onto three carets give each its line in text order, far into a wrapped line too",
        pasted == expected,
        format!("{pasted:?}"),
    );
    undo(&view);
    check("one undo takes the paste back everywhere", text(&view) == original, "");
    edit::set_carets(&view, vec![short..short, tail..tail]);
    command(&view, sel!(cancelOperation:));
    check(
        "Esc leaves one caret",
        edit::carets(&view).len() == 1,
        format!("{:?}", edit::carets(&view)),
    );
    helpers::next_turn(accents);
}

/// The byte offset of UTF-16 offset `at` in `text`.
fn byte_at(text: &str, at: usize) -> usize {
    let mut units = 0;
    for (byte, c) in text.char_indices() {
        if units >= at {
            return byte;
        }
        units += c.len_utf16();
    }
    text.len()
}

/// A dead key marks `´` at the view's caret, then `é` goes in at every caret; the accent menu of a held `e` replaces
/// the `e` before every caret.
fn accents() {
    let (Some(view), Some(held)) = (open("dead-key.txt"), open("held-key.txt")) else {
        return give_up(SCENARIO, "the files for accents open in editors");
    };
    edit::set_carets(&view, vec![0..0, 3..3, 6..6]);
    let not_found = NSRange::new(NSNotFound.cast_unsigned(), 0);
    // SAFETY: Marked text as an NSString, one of the two types the method takes, as the input method sends it.
    unsafe { view.setMarkedText_selectedRange_replacementRange(&ns("´"), NSRange::new(1, 0), not_found) };
    let composing = edit::carets(&view).len();
    editor::type_text(&view, "é");
    check(
        "a dead key leaves the other carets, and the accented letter goes in at every one",
        composing == 3 && text(&view) == "ée1\née2\née3\n" && !view.hasMarkedText(),
        format!("{composing} carets while composing, {:?}", text(&view)),
    );
    edit::set_carets(&held, vec![1..1, 4..4, 7..7]);
    // SAFETY: An NSString with the range of the letter before the view's caret, as the accent menu of a held key sends.
    unsafe { held.insertText_replacementRange(&ns("é"), NSRange::new(6, 1)) };
    check(
        "a letter chosen from the menu of a held key replaces the letter before every caret",
        text(&held) == "é1\né2\né3\n",
        format!("{:?}", text(&held)),
    );
    editor::save_all();
    finish(SCENARIO);
}
