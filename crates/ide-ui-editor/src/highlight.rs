//! Colours of the text, lexed in slices that leave the main thread free. They are rendering attributes of the layout
//! manager, painted for the lines on screen and the rest once they come into view: an attribute of the storage would
//! make TextKit 2 lay its paragraph out again from estimated heights, which moves the lines on screen and the places a
//! jump lands on. A grammar's colours take the lexer's place where they are shown (`structure`), and the language
//! server's paint over both. The font traits of Markdown and of a theme change the layout and so go into the storage, but
//! only for the lines on screen (`traits`).

mod brackets;
mod lines;
mod traits;

use objc2::DefinedClass;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSTextElementProvider;
use std::ops::Range;
use std::time::{Duration, Instant};

use ide_document::{Change, Text};
use objc2::sel;
use objc2_app_kit::{NSColor, NSForegroundColorAttributeName, NSTextContentStorage, NSTextLayoutManager, NSView};
use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize};

use crate::followers::Turn;
use crate::held::paint::Unpainted;
use crate::style::{palette_color, token_color};
use crate::util::{constant, with_editing};
use crate::view::{EditorTextView, Follower};
use ide_ui_common::paint;

/// How long one slice of background colouring may hold the main thread.
const SLICE: Duration = Duration::from_millis(4);

/// The lines that wait to be coloured move with the text.
pub(crate) const LINES: Follower =
    Follower::each(ide_core::signpost::name!("edit: highlight"), Turn::Track, edited).restarting(recolor_all);

/// The lines an edit touched are coloured on the next turn.
pub(crate) const COLOURS: Follower = Follower::once(
    ide_core::signpost::name!("edit: schedule highlight"),
    Turn::Schedule,
    |view, _| schedule(view),
);

/// Marks the lines `change` touched for painting, which `schedule` then does.
pub(crate) fn edited(view: &EditorTextView, change: &Change) {
    let (first, old_end, new_end) = (change.start.line, change.old_end.line, change.new_end.line);
    view.ivars()
        .paint
        .unpainted
        .borrow_mut()
        .edited(first, old_end, new_end);
    if has_traits(view) {
        view.ivars().paint.unstyled.borrow_mut().edited(first, old_end, new_end);
    }
}

/// Marks `lines`, whose colours changed, for painting.
fn changed(view: &EditorTextView, lines: Range<usize>) {
    if has_traits(view) {
        view.ivars().paint.unstyled.borrow_mut().add(lines.clone());
    }
    view.ivars().paint.unpainted.borrow_mut().add(lines);
}

/// Colours what an edit changed once the run loop comes round.
pub(crate) fn schedule(view: &EditorTextView) {
    view.later(sel!(ideColorStep), 0.0);
}

fn has_traits(view: &EditorTextView) -> bool {
    traits::any(&view.document())
}

/// Lexes and paints the visible lines and, in a step that had nothing to paint on screen, lexes a slice of the rest
/// while the document is not lexed through. The step after a keystroke thus shares its turn of the run loop with
/// little more than the keystroke's own drawing, and catching up above the screen stops when the slice is over. Whether
/// it lexed anything.
pub(crate) fn step(view: &EditorTextView) -> bool {
    let start = Instant::now();
    let visible = visible_lines(view);
    let lines = view.document_mut().highlight_within(visible.clone(), SLICE);
    let mut lexed = lines.is_some();
    if let Some(lines) = lines {
        changed(view, lines);
    }
    if !paint_due(view, &visible) {
        let more = view
            .document_mut()
            .highlight_more(SLICE.saturating_sub(start.elapsed()));
        lexed |= more.is_some();
        if let Some(lines) = more {
            changed(view, lines);
            paint_due(view, &visible);
        }
    }
    if !view.document().is_highlighted() {
        view.later(sel!(ideColorStep), 0.01);
    }
    lexed
}

/// After TextKit laid out the lines on screen: those whose colours wait get them before they are drawn.
pub(crate) fn laid_out(view: &EditorTextView) {
    if view.ivars().paint.unpainted.borrow().is_empty() && view.ivars().paint.unstyled.borrow().is_empty() {
        return;
    }
    let visible = visible_lines(view);
    if view.ivars().paint.unpainted.borrow().meets(&visible)
        || view.ivars().paint.unstyled.borrow().meets(&on_screen(view, &visible))
    {
        paint_due(view, &visible);
    }
}

/// Colours everything again, after the whole text was replaced or its language changed.
pub(crate) fn recolor_all(view: &EditorTextView) {
    let traits = has_traits(view);
    if view.ivars().paint.styled.get() && !traits {
        view.ivars().paint.styled.set(false);
        if let Some(storage) = view.storage() {
            let whole = NSRange::new(0, storage.length());
            with_editing(&storage, || {
                traits::plain(&storage, whole, view.ivars().font_size.get())
            });
        }
    }
    let lines = view.document().text().line_count();
    let visible = visible_lines(view);
    let _ = view.document_mut().highlight_within(visible.clone(), SLICE);
    *view.ivars().paint.unpainted.borrow_mut() = Unpainted::default();
    *view.ivars().paint.unstyled.borrow_mut() = Unpainted::default();
    changed(view, 0..lines.max(1));
    paint_due(view, &visible);
    schedule(view);
}

/// The lines of `visible` from the top of the screen down: the font traits of a line above it would make TextKit lay
/// it out from an estimated height, which moves the lines below.
fn on_screen(view: &EditorTextView, visible: &Range<usize>) -> Range<usize> {
    lines::from_top(line_at(view, NSPoint::new(0.0, view.visibleRect().origin.y)), visible)
}

/// Paints the lines of `lines` whose colours wait; whether there were any.
fn paint_due(view: &EditorTextView, lines: &Range<usize>) -> bool {
    let due = view.ivars().paint.unpainted.borrow_mut().take_in(lines);
    let restyle = view
        .ivars()
        .paint
        .unstyled
        .borrow_mut()
        .take_in(&on_screen(view, lines));
    let painted = !due.is_empty() || !restyle.is_empty();
    for restyle in restyle {
        if traits::paint(view, restyle.clone()) {
            // Markdown's font traits may change the heights of the lines they style.
            crate::viewport::forget(view);
        } else {
            view.ivars().paint.unstyled.borrow_mut().add(restyle);
        }
    }
    let mut coloured = false;
    for due in due {
        if let Some(utf16) = paint_shown(view, due.clone()) {
            crate::lsp::paint_tokens(view, &utf16);
            coloured = true;
            if utf16.start < utf16.end && crate::host::style().redraw_painted_lines {
                redraw(view, &due);
            }
        } else {
            view.ivars().paint.unpainted.borrow_mut().add(due);
        }
    }
    if coloured {
        view.paint_found();
    }
    painted
}

/// Has the paragraphs of `lines` that TextKit already drew draw again: a change of rendering attributes alone leaves
/// their drawing as it was, so colours painted after the first layout would not show until the line is laid out anew.
fn redraw(view: &EditorTextView, lines: &Range<usize>) {
    let rect = crate::viewport::rect_of_lines(view, lines).unwrap_or_else(|| view.visibleRect());
    if rect.size.height > 0.0 {
        redraw_in(view, view, rect);
    }
}

/// Marks `rect` of `view`, in the coordinates of `editor`, and of every view of TextKit's inside it for drawing; the
/// crate's own views, such as the overlays, draw no text colours.
fn redraw_in(editor: &EditorTextView, view: &NSView, rect: NSRect) {
    for child in view.subviews().iter() {
        if child.class().name().to_bytes().starts_with(b"IDE") {
            continue;
        }
        let local = child.convertRect_fromView(rect, Some(editor));
        let bounds = child.bounds();
        let top = local.origin.y.max(bounds.origin.y);
        let bottom = (local.origin.y + local.size.height).min(bounds.origin.y + bounds.size.height);
        if top < bottom {
            child.setNeedsDisplayInRect(NSRect::new(
                NSPoint::new(bounds.origin.x, top),
                NSSize::new(bounds.size.width, bottom - top),
            ));
            redraw_in(editor, &child, rect);
        }
    }
}

/// Has the lines of the UTF-16 range `range` draw again, whose colours changed after TextKit drew them.
#[cfg(feature = "lsp")]
pub(crate) fn redraw_utf16(view: &EditorTextView, range: &Range<usize>) {
    redraw(view, &lines_of(view, range));
}

/// Paints those of `lines` that are on screen, whose colours the grammar worked out anew, and the others once they are.
#[cfg(feature = "syntax")]
pub(crate) fn recoloured(view: &EditorTextView, lines: &[Range<usize>]) {
    if lines.is_empty() {
        return;
    }
    let visible = visible_lines(view);
    for lines in lines {
        changed(view, lines.clone());
    }
    paint_due(view, &visible);
    for lines in lines {
        let shown = lines.start.max(visible.start)..lines.end.min(visible.end);
        if !shown.is_empty() {
            redraw(view, &shown);
        }
    }
}

/// Gives the UTF-16 range `range` the colours of the lexing again, which a language server's then paint over.
pub(crate) fn repaint(view: &EditorTextView, range: &Range<usize>) {
    let lines = lines_of(view, range);
    let _ = view.ivars().paint.unpainted.borrow_mut().take_in(&lines);
    let _ = paint_shown(view, lines);
}

/// The lines the UTF-16 range `range` touches.
fn lines_of(view: &EditorTextView, range: &Range<usize>) -> Range<usize> {
    lines::touched(view.document().text(), range)
}

fn layout_of(view: &EditorTextView) -> Option<(Retained<NSTextLayoutManager>, Retained<NSTextContentStorage>)> {
    Some((view.textLayoutManager()?, view.textContentStorage()?))
}

/// The colours of `line` of `document`, which `view` shows, by columns: the grammar's where it has the line, else the
/// lexer's and those of Markdown's source.
pub(crate) fn colours(
    view: &EditorTextView,
    document: &ide_document::Document,
    line: usize,
) -> Vec<(Range<u32>, Retained<NSColor>)> {
    if let Some(parsed) = crate::line_colours::of(view, line) {
        return parsed
            .into_iter()
            .filter_map(|(columns, code)| Some((columns, paint::code(code)?)))
            .collect();
    }
    let lexed = document
        .spans(line)
        .iter()
        .map(|span| (span.start..span.end, token_color(span.kind)));
    let styled = document
        .styles(line)
        .iter()
        .filter_map(|styled| Some((styled.start..styled.end, palette_color(styled.style.token?))));
    lexed.chain(styled).collect()
}

/// Sets the colours of `lines` as rendering attributes from the document's spans; the UTF-16 range painted, unless
/// the view holds other text than the document.
fn paint_shown(view: &EditorTextView, lines: Range<usize>) -> Option<Range<usize>> {
    let (layout, content) = layout_of(view)?;
    let document = view.document();
    let depths = if crate::host::bracket_colors() {
        document.bracket_depths(lines.clone())
    } else {
        Vec::new()
    };
    let text = document.text();
    let length = text.len_utf16();
    if view.storage()?.length() != length {
        return None;
    }
    let key = constant!(NSForegroundColorAttributeName);
    let plain: Retained<AnyObject> = paint::editor_text().into();
    let mut painted: Option<Range<usize>> = None;
    let first = lines.start;
    for line in lines {
        let Some(whole) = line_range(text, line, length) else {
            break;
        };
        let utf16 = whole.location..whole.location + whole.length;
        let set = |range: &Range<usize>, color: &AnyObject| {
            if let Some(range) = ide_ui_common::text_view::text_range(&content, range) {
                // SAFETY: The value of the foreground colour attribute is a colour.
                unsafe { layout.addRenderingAttribute_value_forTextRange(key, Some(color), &range) };
            }
        };
        set(&utf16, &plain);
        for (columns, color) in colours(view, &document, line) {
            if let Some(part) = part(whole, columns.start, columns.end) {
                let color: Retained<AnyObject> = color.into();
                set(&(part.location..part.location + part.length), &color);
            }
        }
        for bracket in depths.get(line - first).into_iter().flatten() {
            let column = bracket.column;
            if let (Some(color), Some(part)) = (brackets::color(bracket), part(whole, column, column + 1)) {
                let color: Retained<AnyObject> = color.into();
                set(&(part.location..part.location + part.length), &color);
            }
        }
        painted = Some(painted.map_or(utf16.start, |p| p.start)..utf16.end);
    }
    painted
}

/// Gives `string`, which holds line `line` of `view` from its start, the colours and font traits the
/// view shows for that line once it is on screen.
#[cfg(feature = "sticky")]
pub(super) fn paint_copy(view: &EditorTextView, line: usize, string: &objc2_foundation::NSMutableAttributedString) {
    let document = view.document();
    let whole = NSRange::new(0, string.length());
    let key = constant!(NSForegroundColorAttributeName);
    // SAFETY: The key is AppKit's foreground colour key and the value a colour.
    unsafe { string.addAttribute_value_range(key, &paint::editor_text(), whole) };
    if traits::any(&document) {
        let styles = traits::styles(view, &document, line);
        traits::set(string, whole, &styles, view.ivars().font_size.get());
    }
    for (columns, color) in colours(view, &document, line) {
        if let Some(range) = part(whole, columns.start, columns.end) {
            // SAFETY: AppKit's foreground colour key with a colour value, over a range inside the string.
            unsafe { string.addAttribute_value_range(key, &color, range) };
        }
    }
}

/// The lines on screen with a margin on both sides.
pub(super) fn visible_lines(view: &EditorTextView) -> Range<usize> {
    lines_in(view, view.visibleRect())
}

/// The lines last laid out on screen, with a margin on both sides, without asking TextKit: inside an edit, where the
/// followers run, it must not be asked for its layout.
#[cfg(feature = "syntax")]
pub(crate) fn lines_seen(view: &EditorTextView) -> Range<usize> {
    let seen = crate::viewport::last_lines(view);
    let count = view.document().text().line_count();
    let line = |line: usize| line.min(count.saturating_sub(1));
    lines::with_margin(
        seen.as_ref().map(|seen| line(*seen.start())),
        seen.as_ref().map(|seen| line(*seen.end())),
        count,
    )
}

/// The lines laid out in `rect` of the view, with a margin on both sides.
pub(super) fn lines_in(view: &EditorTextView, rect: objc2_foundation::NSRect) -> Range<usize> {
    let top = line_at(view, NSPoint::new(0.0, rect.origin.y));
    let bottom = line_at(view, NSPoint::new(0.0, rect.origin.y + rect.size.height));
    lines::with_margin(top, bottom, view.document().text().line_count())
}

/// The line laid out at `point` of the view.
pub(crate) fn line_at(view: &EditorTextView, point: NSPoint) -> Option<usize> {
    if let Some(line) = crate::viewport::line_at_y(view, point.y) {
        return Some(line);
    }
    let layout = view.textLayoutManager()?;
    let content = view.textContentStorage()?;
    let origin = view.textContainerOrigin();
    let fragment = layout.textLayoutFragmentForPosition(NSPoint::new(point.x, point.y - origin.y))?;
    let start = content.documentRange().location();
    let offset = content.offsetFromLocation_toLocation(&start, &fragment.rangeInElement().location());
    let text = view.document();
    let byte = text.text().utf16_to_byte(usize::try_from(offset).ok()?).ok()?;
    Some(text.text().line_of(byte))
}

/// The UTF-16 range of line `line` with its line break.
fn line_range(text: &Text, line: usize, length: usize) -> Option<NSRange> {
    lines::line_range(text, line, length).map(|range| NSRange::new(range.start, range.len()))
}

/// Columns `start..end` of a line laid out at `line`, where any of them are inside it.
fn part(line: NSRange, start: u32, end: u32) -> Option<NSRange> {
    lines::part(line.location..line.location + line.length, start, end)
        .map(|range| NSRange::new(range.start, range.len()))
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
