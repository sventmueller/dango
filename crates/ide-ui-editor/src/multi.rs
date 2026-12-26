//! More than one caret: ⌥-click adds one, ⌥-drag selects a column, ⌃⇧↑/↓ add one above or below, ⌘D the next
//! occurrence of the selection and ⇧⌘L all of them. NSTextView keeps one selection and drops empty ranges from several, so the others
//! live here, and every edit or move runs once per caret, from the last to the first, as one undoable step, and what
//! is typed in a row at them is one together; the document model and the language server see each edit as it is
//! made. Marked text of an input method sits at the view's caret only and goes in at each once it is typed.

use std::ops::Range;

use ide_document::{Change, carets};
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, sel};
use objc2_app_kit::{
    NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSPasteboard, NSPasteboardTypeString,
    NSSelectionGranularity, NSTextInputClient, NSTextLayoutManagerSegmentOptions, NSTextLayoutManagerSegmentType,
};
use objc2_foundation::{NSNotFound, NSPoint, NSRange, NSRect, NSString, NSStringCompareOptions};
use splat_i18n::tf;

use crate::followers::Turn;
use crate::held::carets::Carets;
use crate::util::{OnDrop, constant, ns};
use crate::view::{EditorTextView, Follower};

mod model;

use model::Sweep;

fn range_of(r: NSRange) -> Range<usize> {
    r.location..r.location + r.length
}

fn ns_range(r: &Range<usize>) -> NSRange {
    NSRange::new(r.start, r.end - r.start)
}

/// The selections beyond the view's own.
pub(crate) fn extra(view: &EditorTextView) -> Vec<Range<usize>> {
    view.ivars().carets.borrow().extra.clone()
}

/// Whether the view has more than one caret and is not already running an operation at each.
pub(crate) fn active(view: &EditorTextView) -> bool {
    let carets = view.ivars().carets.borrow();
    !carets.extra.is_empty() && !carets.replaying && !carets.committing
}

/// Whether an operation runs at every caret now.
#[cfg(feature = "lsp")]
pub(crate) fn replaying(view: &EditorTextView) -> bool {
    view.ivars().carets.borrow().replaying
}

/// Back to one caret.
pub(crate) fn clear(view: &EditorTextView) {
    end_typing(view);
    view.ivars().due.carets.clear();
    let had = !view.ivars().carets.borrow().extra.is_empty();
    view.ivars().carets.borrow_mut().extra.clear();
    if had {
        view.ivars().around.overlay.redraw();
    }
}

/// The further carets stay on their text.
pub(crate) const CARETS: Follower = Follower::each(ide_core::signpost::name!("edit: carets"), Turn::Track, shift);

/// Keeps the carets on their text while it changes.
pub(crate) fn shift(view: &EditorTextView, change: &Change) {
    follow(view, Some(change));
}

/// Moves the carets with the changes that waited for them, and with `change`.
fn follow(view: &EditorTextView, change: Option<&Change>) {
    let ivars = view.ivars();
    if !ivars.due.carets.follow(&ivars.carets, change, follow_change) {
        crate::editors::once_free(view, |view| {
            follow(view, None);
            view.ivars().around.overlay.redraw();
        });
    }
}

fn follow_change(carets: &mut Carets, change: &Change) {
    if carets.replaying {
        return;
    }
    for range in &mut carets.extra {
        change.carry(range);
    }
}

/// The view's selection changed: unless this module moved it, the user, or undo, went back to one caret. Only this
/// module has the carets in use.
pub(crate) fn selection_changed(view: &EditorTextView) {
    let ours = view
        .ivars()
        .carets
        .try_borrow()
        .map_or(true, |c| c.replaying || c.selecting);
    if !ours {
        clear(view);
    }
    view.ivars().around.overlay.redraw();
}

fn select(view: &EditorTextView, range: &Range<usize>) {
    quietly(view, || view.setSelectedRange(ns_range(range)));
}

/// Runs `f`, whose moves of the view's selection do not count as the user's.
fn quietly(view: &EditorTextView, f: impl FnOnce()) {
    let before = std::mem::replace(&mut view.ivars().carets.borrow_mut().selecting, true);
    let _selecting = OnDrop::new(|| view.ivars().carets.borrow_mut().selecting = before);
    f();
}

/// The input method begins or changes marked text at the view's caret, as a dead key or a Japanese reading does: its
/// moves of the selection leave the other carets, which take the text once it is typed. Whether `end_composing` is
/// due.
pub(crate) fn begin_composing(view: &EditorTextView) -> bool {
    if !active(view) {
        return false;
    }
    view.ivars().carets.borrow_mut().selecting = true;
    true
}

/// The marked text is set.
pub(crate) fn end_composing(view: &EditorTextView) {
    view.ivars().carets.borrow_mut().selecting = false;
}

/// Selects `places`, the first as the view's own.
#[cfg(feature = "lsp")]
pub(crate) fn place(view: &EditorTextView, places: Vec<Range<usize>>) {
    put(view, places, 0);
}

/// Selects `selections`, the one at `primary` as the view's own; nothing without that one.
pub(crate) fn put(view: &EditorTextView, mut selections: Vec<Range<usize>>, primary: usize) {
    if primary >= selections.len() {
        return;
    }
    clear(view);
    let main = selections.remove(primary);
    select(view, &main);
    view.ivars().carets.borrow_mut().extra = selections;
    normalize(view);
}

/// Every selection, the view's included, sorted and merged where they meet, with the place of the view's own.
pub(crate) fn selections(view: &EditorTextView) -> (Vec<Range<usize>>, usize) {
    carets::merge(range_of(view.selectedRange()), extra(view))
}

/// Runs `op` at every caret, from the last to the first, as one undoable step; `op` gets the caret's place in
/// document order.
fn at_every_caret(view: &EditorTextView, op: impl Fn(&EditorTextView, usize)) {
    sweep(view, Sweep::backward(), op);
}

/// Runs `op` at every caret in the order of `sweep`. The carets done move by how much the text grew, because the
/// storage may report an operation's edits as one change that spans carets.
fn sweep(view: &EditorTextView, mut sweep: Sweep, op: impl Fn(&EditorTextView, usize)) {
    let (ranges, primary) = selections(view);
    {
        let mut carets = view.ivars().carets.borrow_mut();
        carets.replaying = true;
        carets.done.clear();
    }
    let replaying = OnDrop::new(|| view.ivars().carets.borrow_mut().replaying = false);
    crate::util::undo_step(view, || {
        for index in sweep.order(ranges.len()) {
            let Some(range) = ranges.get(index).and_then(|range| sweep.left_of(range)) else {
                let gone = sweep.edge();
                view.ivars().carets.borrow_mut().done.push((index, gone..gone));
                continue;
            };
            let before = view.string().length();
            view.setSelectedRange(ns_range(&range));
            op(view, index);
            let grown = isize::try_from(view.string().length()).unwrap_or(0) - isize::try_from(before).unwrap_or(0);
            let now = range_of(view.selectedRange());
            sweep.record(now.start, grown);
            let mut carets = view.ivars().carets.borrow_mut();
            if !sweep.is_forward() {
                model::shift(&mut carets.done, grown);
            }
            carets.done.push((index, now));
        }
    });
    drop(replaying);
    let (main, others) = {
        let mut carets = view.ivars().carets.borrow_mut();
        model::split(std::mem::take(&mut carets.done), primary)
    };
    view.ivars().carets.borrow_mut().extra = others;
    if let Some(main) = main {
        select(view, &main);
    }
    normalize(view);
}

/// Merges carets that ran into each other, as deleting between them does.
fn normalize(view: &EditorTextView) {
    let (merged, index) = selections(view);
    let (primary, others) = model::split(merged.into_iter().enumerate().collect(), index);
    view.ivars().carets.borrow_mut().extra = others;
    if let Some(primary) = primary {
        select(view, &primary);
    }
    view.ivars().around.overlay.redraw();
}

fn insert_text(view: &EditorTextView, text: &AnyObject) {
    // SAFETY: The inserted object is the string the keyboard or the pasteboard gave, one of the types the method takes.
    unsafe { view.insertText_replacementRange(text, NSRange::new(NSNotFound.cast_unsigned(), 0)) };
}

/// Text typed while there are several carets goes to each, in place of the marked text at the view's caret or of
/// what `replacement` takes around it; whether it was taken. A replacement elsewhere leaves one caret.
pub(crate) fn insert(view: &EditorTextView, text: &AnyObject, replacement: NSRange) -> bool {
    if !active(view) {
        return false;
    }
    if view.hasMarkedText() {
        let marked = range_of(view.markedRange());
        quietly(view, || {
            // NSTextView commits the marked text through insertText:replacementRange:, which must not spread it.
            view.ivars().carets.borrow_mut().committing = true;
            let committing = OnDrop::new(|| view.ivars().carets.borrow_mut().committing = false);
            view.unmarkText();
            drop(committing);
            view.setSelectedRange(ns_range(&marked));
        });
    } else if replacement.location != NSNotFound.cast_unsigned() && !spread(view, &range_of(replacement)) {
        clear(view);
        return false;
    }
    begin_typing(view);
    at_every_caret(view, |view, _| insert_text(view, text));
    true
}

/// Keeps what is typed at every caret one undoable step, as typing at one caret is, until the carets go, another
/// command runs or the view loses the focus: each key would be a step of its own, since the carets' edits lie apart.
fn begin_typing(view: &EditorTextView) {
    let Some(undo) = view.undoManager() else { return };
    if view.ivars().carets.borrow().typing && !undo.groupsByEvent() {
        // The view's undo closes this group before it takes it back (`window_undo`).
        if undo.groupingLevel() == 0 {
            undo.beginUndoGrouping();
        }
        return;
    }
    view.breakUndoCoalescing();
    if undo.groupsByEvent() && undo.groupingLevel() == 1 {
        undo.endUndoGrouping();
    }
    if undo.groupingLevel() != 0 {
        return;
    }
    // The group stays at the top level, which undo may close; nested in the run loop's, undo would throw.
    undo.setGroupsByEvent(false);
    undo.beginUndoGrouping();
    view.ivars().carets.borrow_mut().typing = true;
}

/// Closes the undo group of what was typed at every caret.
pub(crate) fn end_typing(view: &EditorTextView) {
    let Ok(mut carets) = view.ivars().carets.try_borrow_mut() else {
        crate::editors::once_free(view, end_typing);
        return;
    };
    if !std::mem::take(&mut carets.typing) {
        return;
    }
    drop(carets);
    if let Some(undo) = view.undoManager() {
        if undo.groupingLevel() == 1 {
            undo.endUndoGrouping();
        }
        undo.setGroupsByEvent(true);
    }
}

/// Selects at every caret what `replacement` takes around the view's caret, in whole characters; whether it holds
/// that caret.
fn spread(view: &EditorTextView, replacement: &Range<usize>) -> bool {
    let (ranges, primary) = selections(view);
    let Some(main) = ranges.get(primary) else { return false };
    let string = view.string();
    let Some(spread) = carets::spread(main, replacement, &ranges, string.length()) else {
        return false;
    };
    let mut spread: Vec<Range<usize>> = spread
        .iter()
        .map(|r| {
            if r.is_empty() {
                r.clone()
            } else {
                range_of(string.rangeOfComposedCharacterSequencesForRange(ns_range(r)))
            }
        })
        .collect();
    let main = spread.remove(primary);
    view.ivars().carets.borrow_mut().extra = spread;
    select(view, &main);
    normalize(view);
    true
}

/// A command of the keyboard while there are several carets: moves, deletions and insertions run at each, Esc
/// leaves one, anything else leaves one and runs as usual. Whether it was taken.
pub(crate) fn command(view: &EditorTextView, command: Sel) -> bool {
    if !active(view) {
        return false;
    }
    if command == sel!(cancelOperation:) {
        clear(view);
        return true;
    }
    let name = command.name().to_string_lossy();
    if !model::runs_everywhere(&name) {
        clear(view);
        return false;
    }
    if model::types(&name) {
        begin_typing(view);
    } else {
        end_typing(view);
    }
    let order = if model::deletes_forward(&name) {
        Sweep::forward()
    } else {
        Sweep::backward()
    };
    // SAFETY: The selector is one the keyboard sent this view, which it answers as it did a moment ago.
    sweep(view, order, |view, _| unsafe { view.doCommandBySelector(command) });
    true
}

/// Pastes one line of the clipboard per caret when it holds as many lines, else all of it at each; whether it was
/// taken.
pub(crate) fn paste(view: &EditorTextView) -> bool {
    if !active(view) {
        return false;
    }
    let pasteboard = NSPasteboard::generalPasteboard();
    if let Some(text) = pasteboard.stringForType(constant!(NSPasteboardTypeString)) {
        paste_text(view, &text.to_string());
    }
    true
}

/// Inserts `text` at every caret, one line each when it has as many lines as there are carets.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub fn paste_text(view: &EditorTextView, text: &str) {
    end_typing(view);
    let pieces = carets::pieces(text, selections(view).0.len());
    at_every_caret(view, |view, index| {
        insert_text(view, &ns(pieces.get(index).map_or("", String::as_str)));
    });
}

/// Copies every selection, one line each; whether it was taken.
pub(crate) fn copy(view: &EditorTextView) -> bool {
    if !active(view) {
        return false;
    }
    if let Some(text) = copied(view) {
        let pasteboard = NSPasteboard::generalPasteboard();
        pasteboard.clearContents();
        pasteboard.setString_forType(&ns(&text), constant!(NSPasteboardTypeString));
    }
    true
}

/// The text of every selection that is not empty, one per line, in document order.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub fn copied(view: &EditorTextView) -> Option<String> {
    let string = view.string();
    let parts: Vec<String> = selections(view)
        .0
        .iter()
        .filter(|r| !r.is_empty())
        .map(|r| string.substringWithRange(ns_range(r)).to_string())
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

/// Copies and then deletes every selection; whether it was taken.
pub(crate) fn cut(view: &EditorTextView) -> bool {
    if !copy(view) {
        return false;
    }
    end_typing(view);
    at_every_caret(view, |view, _| {
        if view.selectedRange().length > 0 {
            insert_text(view, &ns(""));
        }
    });
    true
}

/// Adds a caret at UTF-16 offset `at`; the view's selection becomes one of the others.
fn add_caret(view: &EditorTextView, at: Range<usize>) {
    let primary = range_of(view.selectedRange());
    if primary == at || extra(view).contains(&at) {
        return;
    }
    view.ivars().carets.borrow_mut().extra.push(primary);
    select(view, &at);
    normalize(view);
    view.scrollRangeToVisible(ns_range(&at));
}

/// Adds a caret on the row above the first caret, or below the last, where ↑ or ↓ would move it. NSTextView's own
/// move keeps to the place on screen across tabs, emoji, combining marks and wrapped lines and never ends inside a
/// character, which the same UTF-16 column on the next line does.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub fn add_vertical(view: &EditorTextView, up: bool) {
    let (ranges, _) = selections(view);
    let edge = if up { ranges.first() } else { ranges.last() };
    let Some(edge) = edge.map(|r| r.end) else { return };
    let primary = range_of(view.selectedRange());
    let target = row_beside(view, edge, up);
    select(view, &primary);
    if let Some(target) = target {
        add_caret(view, target..target);
    }
}

/// Where ↑ or ↓ moves a caret at `at`, unless it stays on its row, as on the first or the last.
fn row_beside(view: &EditorTextView, at: usize, up: bool) -> Option<usize> {
    use objc2_app_kit::NSStandardKeyBindingResponding;
    let before = ide_ui_common::text_view::rect_of(view, at..at)?;
    quietly(view, || {
        view.setSelectedRange(NSRange::new(at, 0));
        // SAFETY: NSTextView's own moves of the selection, which read nothing of the sender.
        unsafe {
            if up {
                view.moveUp(None);
            } else {
                view.moveDown(None);
            }
        }
    });
    let moved = view.selectedRange().location;
    let after = ide_ui_common::text_view::rect_of(view, moved..moved)?;
    model::on_other_row(before.origin.y, after.origin.y, up).then_some(moved)
}

fn word_or_selection(view: &EditorTextView) -> Range<usize> {
    let primary = range_of(view.selectedRange());
    if !primary.is_empty() {
        return primary;
    }
    range_of(view.selectionRangeForProposedRange_granularity(ns_range(&primary), NSSelectionGranularity::SelectByWord))
}

/// Where the text of `own` in `string` occurs first within `range`, in the same case.
fn occurrence(string: &NSString, own: &Range<usize>, range: Range<usize>) -> Option<Range<usize>> {
    let needle = string.substringWithRange(ns_range(own));
    let found = string.rangeOfString_options_range(&needle, NSStringCompareOptions::empty(), ns_range(&range));
    (found.location != NSNotFound.cast_unsigned()).then(|| range_of(found))
}

/// Selects the word at the cursor, or adds the next occurrence of the selection as a further selection.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub fn add_next_occurrence(view: &EditorTextView) {
    let primary = range_of(view.selectedRange());
    if primary.is_empty() {
        select(view, &word_or_selection(view));
        return;
    }
    let string = view.string();
    let find = |range| occurrence(&string, &primary, range);
    if let Some(found) = model::next_occurrence(&primary, &selections(view).0, string.length(), find) {
        add_caret(view, found);
    }
}

/// From this many places on "Alle Vorkommen auswählen" selects none, as every key would edit each of them.
const MOST_OCCURRENCES: usize = 1000;

/// Selects every place "Nächstes Vorkommen hinzufügen" would add one after the other; with too many of them the
/// selection stays as it is and the status bar says so.
pub(crate) fn select_all_occurrences(view: &EditorTextView) {
    let own = word_or_selection(view);
    if own.is_empty() {
        return;
    }
    let string = view.string();
    let find = |range| occurrence(&string, &own, range);
    match model::occurrences(&own, string.length(), MOST_OCCURRENCES, find) {
        Some(places) => put(view, places, 0),
        None => crate::status::note(
            view,
            &tf(
                "Auswahl unverändert: {} oder mehr Vorkommen",
                &[&MOST_OCCURRENCES.to_string()],
            ),
        ),
    }
}

/// Selects the block between `from` and `to`, points of the view: one selection per line, empty where the line is
/// too short or the block has no width.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub fn column(view: &EditorTextView, from: NSPoint, to: NSPoint) {
    let (Some(first), Some(last)) = (
        crate::highlight::line_at(view, from),
        crate::highlight::line_at(view, to),
    ) else {
        return;
    };
    let (left, right) = (from.x.min(to.x), from.x.max(to.x));
    let mut ranges = vec![];
    for line in model::column_lines(first, last) {
        let Some(start) = view.line_start(line) else { continue };
        let Some(row) = ide_ui_common::text_view::rect_of(view, start..start) else {
            continue;
        };
        let y = row.origin.y + row.size.height / 2.0;
        let a = view.characterIndexForInsertionAtPoint(NSPoint::new(left, y));
        let b = view.characterIndexForInsertionAtPoint(NSPoint::new(right, y));
        let end_of_line = view.line_start(line + 1).map_or_else(
            || view.document().text().len_utf16(),
            |next| next - newline_length(view, next),
        );
        ranges.push(a.clamp(start, end_of_line)..b.clamp(start, end_of_line));
    }
    let Some(primary) = ranges.pop() else { return };
    view.ivars().carets.borrow_mut().extra = ranges;
    select(view, &primary);
    normalize(view);
}

fn newline_length(view: &EditorTextView, next_line: usize) -> usize {
    let string = view.string();
    model::newline_length(
        next_line.checked_sub(2).map(|i| string.characterAtIndex(i)),
        next_line.checked_sub(1).map(|i| string.characterAtIndex(i)),
    )
}

/// ⌥-click adds a caret and ⌥-drag selects a column block; whether `event` was one of them.
pub(crate) fn option_mouse(view: &EditorTextView, event: &NSEvent) -> bool {
    let flags = event.modifierFlags() & NSEventModifierFlags::DeviceIndependentFlagsMask;
    if flags != NSEventModifierFlags::Option {
        return false;
    }
    let Some(window) = view.window() else { return false };
    let start = view.convertPoint_fromView(event.locationInWindow(), None);
    let mut dragged = false;
    while let Some(next) = window.nextEventMatchingMask(NSEventMask::LeftMouseDragged | NSEventMask::LeftMouseUp) {
        if next.r#type() == NSEventType::LeftMouseUp {
            break;
        }
        let point = view.convertPoint_fromView(next.locationInWindow(), None);
        dragged |= model::is_drag(point.x - start.x, point.y - start.y);
        if dragged {
            view.autoscroll(&next);
            column(view, start, point);
        }
    }
    if !dragged {
        let at = view.characterIndexForInsertionAtPoint(start);
        add_caret(view, at..at);
    }
    true
}

/// The rectangles `range` takes on screen, in the view's coordinates, line by line.
pub(crate) fn rects(view: &EditorTextView, range: Range<usize>) -> Vec<NSRect> {
    let (Some(layout), Some(content)) = (view.textLayoutManager(), view.textContentStorage()) else {
        return vec![];
    };
    let Some(text_range) = ide_ui_common::text_view::text_range(&content, &range) else {
        return vec![];
    };
    let origin = view.textContainerOrigin();
    let out = std::cell::RefCell::new(vec![]);
    let block = block2::RcBlock::new(
        |_: *mut objc2_app_kit::NSTextRange,
         frame: NSRect,
         _: f64,
         _: std::ptr::NonNull<objc2_app_kit::NSTextContainer>|
         -> objc2::runtime::Bool {
            crate::util::guarded(objc2::runtime::Bool::NO, || {
                out.borrow_mut().push(NSRect::new(
                    NSPoint::new(frame.origin.x + origin.x, frame.origin.y + origin.y),
                    frame.size,
                ));
                objc2::runtime::Bool::YES
            })
        },
    );
    layout.enumerateTextSegmentsInRange_type_options_usingBlock(
        &text_range,
        NSTextLayoutManagerSegmentType::Selection,
        NSTextLayoutManagerSegmentOptions::RangeNotRequired,
        &block,
    );
    drop(block);
    out.into_inner()
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
