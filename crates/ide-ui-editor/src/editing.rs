//! Typing help as the view makes it, with the edits `ide_document::typing` works out: indentation that follows the
//! line above, closing brackets and quotes, commenting lines out; and going to a line.

use std::ops::Range;

use ide_document::typing::{self, Step};
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::scale;
use ide_ui_common::ui_size::scaled;
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::NSTextInputClient;
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSTextField};
use objc2_foundation::{NSAttributedString, NSNotFound, NSPoint, NSRange, NSRect, NSSize, NSString};
use splat_i18n::t;

use crate::util::ns;
use crate::view::EditorTextView;

mod model;

fn text_of(object: &AnyObject) -> Option<String> {
    if let Some(s) = object.downcast_ref::<NSString>() {
        return Some(s.to_string());
    }
    object
        .downcast_ref::<NSAttributedString>()
        .map(|s| s.string().to_string())
}

/// The view's text from UTF-16 offset `from` to `to`, widened to whole characters: where it starts and what it says.
fn piece(view: &EditorTextView, from: usize, to: usize) -> (usize, String) {
    let string = view.string();
    let to = to.min(string.length());
    let from = from.min(to);
    if from == to {
        return (from, String::new());
    }
    let range = string.rangeOfComposedCharacterSequencesForRange(NSRange::new(from, to - from));
    (range.location, string.substringWithRange(range).to_string())
}

/// `selection` counted from `start`, the start of a piece of the text.
fn within(selection: NSRange, start: usize) -> Range<usize> {
    selection.location - start..selection.end() - start
}

/// Makes `step`, worked out on a piece of the text that starts at UTF-16 offset `start`.
fn make(view: &EditorTextView, start: usize, step: Step) {
    let range = |r: Range<usize>| NSRange::new(r.start + start, r.end - r.start);
    match step {
        Step::Move(at) => view.setSelectedRange(NSRange::new(at + start, 0)),
        Step::Type { text, select } => {
            insert(view, &text);
            if let Some(select) = select {
                view.setSelectedRange(range(select));
            }
        }
        Step::Retype { range: typed, text } => {
            view.setSelectedRange(range(typed));
            insert(view, &text);
        }
        Step::Replace { range: replaced, text } => replace(view, range(replaced), &text),
    }
}

fn insert(view: &EditorTextView, text: &str) {
    // SAFETY: The inserted object is an NSString, one of the two types this method accepts.
    unsafe { view.insertText_replacementRange(&ns(text), NSRange::new(NSNotFound.cast_unsigned(), 0)) };
}

/// macOS's "period with double-space" comes from the input system as ". " in place of the space before the caret,
/// whatever the view's substitution switches say; in code the second space stays a space. Whether it was that.
pub(crate) fn double_space(view: &EditorTextView, object: &AnyObject, replacement: NSRange) -> bool {
    let selection = view.selectedRange();
    let substituted = model::is_double_space(
        replacement.location..replacement.end(),
        selection.location..selection.end(),
        text_of(object).as_deref(),
        || piece(view, replacement.location, selection.location).1,
    );
    if substituted {
        insert(view, " ");
    }
    substituted
}

/// Offers a key with ⌥ but without ⌘ or ⌃, such as ⌥⇧F, to the menu bar before the view types the character it makes:
/// AppKit hands such keys to the text view first, so a menu item with that shortcut would never fire. A letter of the
/// user's alphabet is typed instead. Whether an item fired.
pub(crate) fn menu_shortcut(view: &EditorTextView, event: &NSEvent) -> bool {
    let flags = event.modifierFlags();
    if !flags.contains(NSEventModifierFlags::Option)
        || flags.intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Control)
        || view.hasMarkedText()
        || event
            .characters()
            .is_some_and(|typed| model::types_a_letter(&typed.to_string()))
    {
        return false;
    }
    NSApplication::sharedApplication(view.mtm())
        .mainMenu()
        .is_some_and(|menu| menu.performKeyEquivalent(event))
}

/// Closes brackets and quotes as they are typed, steps over a closing one already there, and wraps a selection in a
/// pair; whether it handled `object`.
pub(crate) fn typed(view: &EditorTextView, object: &AnyObject, replacement: NSRange) -> bool {
    if replacement.location != NSNotFound.cast_unsigned() || view.document().read_only().is_some() {
        return false;
    }
    let Some(text) = text_of(object) else { return false };
    let Some(c) = model::single(&text) else {
        return false;
    };
    let selection = view.selectedRange();
    let (start, piece) = piece(view, selection.location.saturating_sub(1), selection.end() + 1);
    let Some(step) = typing::typed(&piece, within(selection, start), c) else {
        return false;
    };
    make(view, start, step);
    true
}

/// A new line indented like the one above, one level deeper after an opening bracket, colon or block word, with a line
/// that a word such as `end` starts moved one level back; between a bracket pair the closing one moves to a line of its
/// own.
pub(crate) fn newline(view: &EditorTextView) {
    let selection = view.selectedRange();
    let string = view.string();
    let line = string.lineRangeForRange(NSRange::new(selection.location, 0));
    let (start, piece) = piece(view, written_above(&string, line.location), selection.end() + 1);
    let ending = crate::indent::newline(view).as_str().to_string();
    let unit = view.ivars().indent.borrow().clone();
    let step = typing::newline(
        &piece,
        within(selection, start),
        &ending,
        &unit,
        &crate::indent::blocks(view),
    );
    make(view, start, step);
}

/// Where the nearest line above the one starting at `line` that is not blank starts, or the text's start.
fn written_above(string: &NSString, line: usize) -> usize {
    let mut from = line;
    while from > 0 {
        let above = string.lineRangeForRange(NSRange::new(from - 1, 0));
        from = above.location;
        if !string.substringWithRange(above).to_string().trim().is_empty() {
            break;
        }
    }
    from
}

/// Inserts one level of indentation, or indents every selected line.
pub(crate) fn tab(view: &EditorTextView) {
    let selection = view.selectedRange();
    let lines = view.string().lineRangeForRange(selection);
    let (start, piece) = piece(view, lines.location, lines.end());
    let unit = view.ivars().indent.borrow().clone();
    make(view, start, typing::tab(&piece, within(selection, start), &unit));
}

/// Takes one level of indentation from every line the selection touches.
pub(crate) fn untab(view: &EditorTextView) {
    let selection = view.selectedRange();
    let lines = view.string().lineRangeForRange(selection);
    let (start, piece) = piece(view, lines.location, lines.end());
    let unit = view.ivars().indent.borrow().clone();
    let Some(outdent) = typing::untab(&piece, within(selection, start), &unit) else {
        return;
    };
    let replaced = NSRange::new(outdent.range.start + start, outdent.range.len());
    replace(view, replaced, &outdent.text);
    view.setSelectedRange(NSRange::new(outdent.select.start + start, outdent.select.len()));
}

/// Whether `command` is a Tab at several carets that shifted their lines, which it then did.
pub(crate) fn shifts_lines(view: &EditorTextView, command: Sel) -> bool {
    let deeper = command == sel!(insertTab:);
    (deeper || command == sel!(insertBacktab:)) && crate::multi::active(view) && shift_lines(view, deeper)
}

/// Indents the lines the selections of `view` touch one level `deeper`, or takes one away, each line once however many
/// selections touch it, as one undoable step; whether it did, as a Tab at carets within their lines types at each.
fn shift_lines(view: &EditorTextView, deeper: bool) -> bool {
    let (selections, primary) = crate::multi::selections(view);
    let (Some(first), Some(last)) = (selections.first(), selections.last()) else {
        return false;
    };
    let string = view.string();
    let from = string.lineRangeForRange(NSRange::new(first.start, 0)).location;
    let to = string.lineRangeForRange(NSRange::new(last.start, last.len())).end();
    let (start, piece) = piece(view, from, to);
    let within: Vec<Range<usize>> = selections.iter().map(|r| r.start - start..r.end - start).collect();
    let unit = view.ivars().indent.borrow().clone();
    let Some(shifted) = typing::shift_lines(&piece, &within, &unit, deeper) else {
        return false;
    };
    if shifted.edits.is_empty() {
        return true;
    }
    let moved = |range: Range<usize>| range.start + start..range.end + start;
    let edits = shifted.edits.into_iter().map(|(range, text)| (moved(range), text));
    crate::multi::end_typing(view);
    if apply(view, edits.collect()) {
        crate::multi::put(view, shifted.selections.into_iter().map(moved).collect(), primary);
    }
    true
}

/// Comments the selected lines out, or in again when all of them are comments.
pub(crate) fn toggle_comment(view: &EditorTextView) {
    let Some(marker) = view.document().language().and_then(|l| l.line_comment()) else {
        return;
    };
    let selection = view.selectedRange();
    let lines = view.string().lineRangeForRange(selection);
    let (start, piece) = piece(view, lines.location, lines.end());
    make(
        view,
        start,
        typing::toggle_comment(&piece, within(selection, start), marker),
    );
}

/// Replaces `edits`, UTF-16 ranges that do not overlap, as one undoable step; whether the view took every one.
pub(crate) fn apply(view: &EditorTextView, edits: Vec<(Range<usize>, String)>) -> bool {
    view.storage().is_some_and(|storage| {
        ide_ui_common::text_view::apply_edits(view, &storage, ide_document::back_to_front(edits))
    })
}

/// Replaces `range` like typing would, as one undoable step.
fn replace(view: &EditorTextView, range: NSRange, text: &str) {
    if view.shouldChangeTextInRange_replacementString(range, Some(&ns(text))) {
        if let Some(storage) = view.storage() {
            storage.replaceCharactersInRange_withString(range, &ns(text));
        }
        view.didChangeText();
        view.setSelectedRange(NSRange::new(range.location, text.encode_utf16().count()));
    }
}

/// Asks for a line number and puts the cursor at its start.
pub(crate) fn go_to_line(view: &EditorTextView) {
    let mtm = view.mtm();
    let field = NSTextField::textFieldWithString(&ns(""), mtm);
    scale::follow(&field);
    field.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(scaled(120.0), scaled(24.0)),
    ));
    let alert = Alert::new(mtm, t("Gehe zu Zeile"))
        .button(t("OK"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .accessory(&field)
        .focus(&field);
    if !first(alert.run_modal()) {
        return;
    }
    let count = view.document().text().line_count();
    let Some(line) = model::line_to_go(&field.stringValue().to_string(), count) else {
        return;
    };
    if let Some(start) = view.line_start(line) {
        view.setSelectedRange(NSRange::new(start, 0));
        view.scrollRangeToVisible(NSRange::new(start, 0));
    }
}
