//! Code lenses (E372): a row of small text above a line, such as a definition's references or a test's run command.
//! The room for it is the spacing before the line's paragraph, an attribute change without a text change or an undo
//! step, as the kern of the insets is; the paragraph's layout fragment draws the row into it, and a click on a lens
//! runs what it stands for.

use std::ops::Range;
use std::rc::Rc;

use ide_document::Change;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, Message};
use objc2_app_kit::{
    NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSMutableParagraphStyle, NSParagraphStyle,
    NSParagraphStyleAttributeName, NSStringDrawing, NSTextInputClient, NSTextLayoutFragment,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRange, NSRect, NSSize, NSString};

use crate::followers::Turn;
use crate::held::lenses::{Lenses, Part, Row};
use crate::lsp::editor::{LensLine, LensPart};
use crate::util::{constant, ns, with_editing};
use crate::view::{EditorTextView, Follower};
use ide_ui_common::paint;

/// Between two lenses of a row, where a thin bar parts them.
const SEPARATOR: &str = "  |  ";

/// The size of a lens's text for an editor whose text has `font_size`.
fn font(font_size: f64) -> Retained<NSFont> {
    NSFont::systemFontOfSize(crate::style::beside_code(10.0, font_size))
}

fn attributes(font: &NSFont, color: &NSColor) -> Retained<NSDictionary<NSString, AnyObject>> {
    NSDictionary::<NSString, AnyObject>::from_retained_objects(
        &[
            constant!(NSFontAttributeName),
            constant!(NSForegroundColorAttributeName),
        ],
        &[font.retain().into(), color.retain().into()],
    )
}

fn width(text: &str, attributes: &NSDictionary<NSString, AnyObject>) -> f64 {
    // SAFETY: The attributes hold a font and a colour, as the method expects.
    unsafe { ns(text).sizeWithAttributes(Some(attributes)) }.width.ceil()
}

/// `rows` sorted by line, the lenses of one line in one row.
fn merged(mut rows: Vec<(usize, Vec<Part>)>) -> Vec<Row> {
    rows.sort_by_key(|(line, _)| *line);
    let mut merged: Vec<Row> = Vec::new();
    for (line, parts) in rows.into_iter().filter(|(_, parts)| !parts.is_empty()) {
        match merged.last_mut() {
            Some(last) if last.line == line => last.parts.extend(parts),
            _ => merged.push(Row { line, parts }),
        }
    }
    merged
}

/// Shows `lines` as the lenses of `view`, in place of the ones it had.
pub(crate) fn set(view: &EditorTextView, lines: Vec<LensLine>) {
    let font = font(view.ivars().font_size.get());
    let measure = attributes(&font, &paint::text_muted());
    let rows = lines
        .into_iter()
        .map(|line| {
            let parts = line
                .parts
                .into_iter()
                .map(|part| Part {
                    width: width(&part.title, &measure),
                    title: part.title,
                    run: part.run,
                })
                .collect();
            (line.line, parts)
        })
        .collect();
    let rows = merged(rows);
    let lines: Vec<usize> = rows.iter().map(|row| row.line).collect();
    {
        view.ivars().added.late_lenses.clear();
        let mut lenses = view.ivars().added.lenses.borrow_mut();
        lenses.band = (font.ascender() - font.descender() + font.leading()).ceil() + 4.0;
        lenses.gap = width(SEPARATOR, &measure);
        lenses.rows = rows;
    }
    restyle(view);
    redraw_lines(view, &lines);
}

/// Shows the lenses of `view` anew after its text changed its size, which their widths and the room above lines follow.
pub(crate) fn renew(view: &EditorTextView) {
    if view.ivars().added.late_lenses.waits() {
        follow(view, None);
    }
    let rows = std::mem::take(&mut view.ivars().added.lenses.borrow_mut().rows);
    if rows.is_empty() {
        return;
    }
    let part = |part: Part| LensPart {
        title: part.title,
        run: part.run,
    };
    let lines = rows
        .into_iter()
        .map(|row| LensLine {
            line: row.line,
            parts: row.parts.into_iter().map(part).collect(),
        })
        .collect();
    set(view, Vec::new());
    set(view, lines);
}

/// The lenses stay above their lines.
pub(crate) const PLACED: Follower = Follower::each(ide_core::signpost::name!("edit: lenses"), Turn::Track, shift);

/// Keeps the lenses on their lines while the text changes: lines below an edit move with it, and a lens whose line
/// the edit took in goes until the server's next answer.
pub(crate) fn shift(view: &EditorTextView, change: &Change) {
    follow(view, Some(change));
}

/// Moves the lenses with the changes that waited for them, and with `change`; whether they could.
fn follow(view: &EditorTextView, change: Option<&Change>) {
    let added = &view.ivars().added;
    let followed = added.late_lenses.follow(&added.lenses, change, |lenses, change| {
        shift_rows(&mut lenses.rows, change);
    });
    if !followed {
        crate::editors::once_free(view, |view| {
            follow(view, None);
            restyle(view);
        });
    }
}

fn shift_rows(rows: &mut Vec<Row>, change: &Change) {
    let (start, old_end, new_end) = (change.start.line, change.old_end.line, change.new_end.line);
    if rows.is_empty() || (start == old_end && start == new_end) {
        return;
    }
    // An edit that ends where a line starts leaves that line whole.
    let whole = change.old_end.utf16 == 0 && old_end > start;
    rows.retain(|row| row.line <= start || row.line > old_end || (whole && row.line == old_end));
    for row in rows.iter_mut().filter(|row| row.line >= old_end && row.line > start) {
        row.line = row.line - old_end + new_end;
    }
}

/// The paragraphs of `lines` in `view`'s text, by UTF-16 offsets; a last line without text has none.
fn paragraphs(view: &EditorTextView, lines: &[usize], length: usize) -> Vec<Range<usize>> {
    let document = view.document();
    let text = document.text();
    let start = |line: usize| {
        text.offset(line, 0, ide_document::Unit::Utf16)
            .ok()
            .and_then(|byte| text.byte_to_utf16(byte).ok())
    };
    lines
        .iter()
        .filter_map(|&line| {
            let from = start(line)?;
            let to = start(line + 1).unwrap_or(length).min(length);
            (from < to).then_some(from..to)
        })
        .collect()
}

/// The runs of `view`'s text whose paragraphs have room above them.
fn spaced_runs(view: &EditorTextView) -> Vec<Range<usize>> {
    let Some(storage) = view.storage() else {
        return Vec::new();
    };
    let key = constant!(NSParagraphStyleAttributeName);
    let length = storage.length();
    let mut runs = Vec::new();
    let mut at = 0;
    while at < length {
        let mut run = NSRange::new(at, 0);
        // SAFETY: The range pointer is a valid local the method writes the attribute's run into.
        let value = unsafe { storage.attribute_atIndex_effectiveRange(key, at, &mut run) };
        let spaced = value
            .and_then(|v| v.downcast::<NSParagraphStyle>().ok())
            .is_some_and(|style| style.paragraphSpacingBefore() > 0.0);
        if spaced {
            runs.push(run.location..run.location + run.length);
        }
        at = (run.location + run.length).max(at + 1);
    }
    runs
}

/// `ranges`, sorted, with those that touch made one, as runs of one attribute value are.
fn joined(ranges: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut joined: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        match joined.last_mut() {
            Some(last) if last.end == range.start => last.end = range.end,
            _ => joined.push(range.clone()),
        }
    }
    joined
}

/// Gives the paragraphs of the lens rows room above them, and takes it from every other paragraph.
fn restyle(view: &EditorTextView) {
    let Some(storage) = view.storage() else { return };
    if view.hasMarkedText() {
        return;
    }
    let (lines, band): (Vec<usize>, f64) = {
        let lenses = view.ivars().added.lenses.borrow();
        (lenses.rows.iter().map(|row| row.line).collect(), lenses.band)
    };
    let length = storage.length();
    let wanted = paragraphs(view, &lines, length);
    let spaced = spaced_runs(view);
    if spaced == joined(&wanted) {
        return;
    }
    let base = view
        .defaultParagraphStyle()
        .unwrap_or_else(NSParagraphStyle::defaultParagraphStyle);
    let roomy = NSMutableParagraphStyle::new();
    roomy.setParagraphStyle(&base);
    roomy.setParagraphSpacingBefore(band);
    let key = constant!(NSParagraphStyleAttributeName);
    with_editing(&storage, || {
        for run in &spaced {
            // SAFETY: The key is AppKit's paragraph style key and the value a paragraph style.
            unsafe { storage.addAttribute_value_range(key, &base, NSRange::new(run.start, run.len())) };
        }
        for paragraph in &wanted {
            // SAFETY: The key is AppKit's paragraph style key and the value a paragraph style.
            unsafe { storage.addAttribute_value_range(key, &roomy, NSRange::new(paragraph.start, paragraph.len())) };
        }
    });
}

/// The editor's own paragraph style in place of a spaced one in `style`, for typing attributes: text typed after a
/// lens's line must not make room of its own.
pub(crate) fn unspaced(style: &AnyObject) -> Option<Retained<NSParagraphStyle>> {
    let style = style.downcast_ref::<NSParagraphStyle>()?;
    if style.paragraphSpacingBefore() <= 0.0 {
        return None;
    }
    let plain = NSMutableParagraphStyle::new();
    plain.setParagraphStyle(style);
    plain.setParagraphSpacingBefore(0.0);
    Some(plain.into_super())
}

/// Has TextKit draw the paragraphs of `lines` again, whose rows may have other lenses now.
fn redraw_lines(view: &EditorTextView, lines: &[usize]) {
    let (Some(layout), Some(content), Some(storage)) =
        (view.textLayoutManager(), view.textContentStorage(), view.storage())
    else {
        return;
    };
    let start = objc2_app_kit::NSTextElementProvider::documentRange(&*content).location();
    for paragraph in paragraphs(view, lines, storage.length()) {
        let at = |offset: usize| content.locationFromLocation_withOffset(&start, isize::try_from(offset).ok()?);
        let (Some(from), Some(to)) = (at(paragraph.start), at(paragraph.end)) else {
            continue;
        };
        if let Some(range) = objc2_app_kit::NSTextRange::initWithLocation_endLocation(
            objc2_app_kit::NSTextRange::alloc(),
            &from,
            Some(&to),
        ) {
            layout.invalidateLayoutForRange(&range);
        }
    }
    crate::viewport::forget(view);
}

/// The first line of the paragraph `fragment` lays out.
fn line_of(view: &EditorTextView, fragment: &NSTextLayoutFragment) -> Option<usize> {
    let content = view.textContentStorage()?;
    let start = objc2_app_kit::NSTextElementProvider::documentRange(&*content).location();
    let offset = content.offsetFromLocation_toLocation(&start, &fragment.rangeInElement().location());
    let document = view.document();
    let byte = document.text().utf16_to_byte(usize::try_from(offset).ok()?).ok()?;
    Some(document.text().line_of(byte))
}

/// Where the lenses of the row above `fragment`'s paragraph go, inside the fragment, each with its index in the row:
/// from where the line's text starts, in the room above its first line.
fn layout(view: &EditorTextView, lenses: &Lenses, fragment: &NSTextLayoutFragment) -> Option<(usize, Vec<NSRect>)> {
    if lenses.rows.is_empty() {
        return None;
    }
    let line = line_of(view, fragment)?;
    let row = lenses.rows.binary_search_by_key(&line, |row| row.line).ok()?;
    let first = crate::gaps::line_fragments(fragment)?.firstObject()?;
    let lead = first.typographicBounds().origin.y;
    if lead + 1.0 < lenses.band {
        return None;
    }
    let indent = {
        let document = view.document();
        let text = document.text();
        let line_text = text.line(line).unwrap_or_default();
        let line_text: &str = &line_text;
        line_text.chars().take_while(|c| *c == ' ' || *c == '\t').count()
    };
    let x = first.typographicBounds().origin.x
        + first
            .locationForCharacterAtIndex(isize::try_from(indent).unwrap_or(0))
            .x;
    let mut rects = Vec::new();
    let mut at = x;
    for part in &lenses.rows[row].parts {
        rects.push(NSRect::new(
            NSPoint::new(at, lead - lenses.band + 1.0),
            NSSize::new(part.width, lenses.band - 2.0),
        ));
        at += part.width + lenses.gap;
    }
    Some((row, rects))
}

/// How far above and beside its text the paragraph `fragment` lays out draws its lenses: the room's height and the
/// row's right end, or `None` without a row.
pub(crate) fn reach(view: &EditorTextView, fragment: &NSTextLayoutFragment) -> Option<(f64, f64)> {
    let lenses = view.ivars().added.lenses.try_borrow().ok()?;
    let (_, rects) = layout(view, &lenses, fragment)?;
    let right = rects.last().map_or(0.0, |r| r.origin.x + r.size.width);
    Some((rects.first().map_or(0.0, |r| r.origin.y), right))
}

/// Draws the row of lenses above the paragraph `fragment` lays out, whose origin is at `point` in `context`.
pub(crate) fn draw_fragment(
    view: &EditorTextView,
    fragment: &NSTextLayoutFragment,
    point: NSPoint,
    context: &objc2_core_graphics::CGContext,
) {
    let Ok(lenses) = view.ivars().added.lenses.try_borrow() else {
        return;
    };
    let Some((row, rects)) = layout(view, &lenses, fragment) else {
        return;
    };
    let graphics = objc2_app_kit::NSGraphicsContext::graphicsContextWithCGContext_flipped(context, true);
    objc2_app_kit::NSGraphicsContext::saveGraphicsState_class();
    objc2_app_kit::NSGraphicsContext::setCurrentContext(Some(&graphics));
    let font = font(view.ivars().font_size.get());
    let plain = attributes(&font, &text_color(view));
    let separator = attributes(&font, &paint::text_faint());
    for (index, (part, rect)) in lenses.rows[row].parts.iter().zip(&rects).enumerate() {
        let at = NSPoint::new(point.x + rect.origin.x, point.y + rect.origin.y);
        // SAFETY: The attributes hold a font and a colour, as the method expects.
        unsafe { ns(&part.title).drawAtPoint_withAttributes(at, Some(&plain)) };
        if index + 1 < rects.len() {
            let after = NSPoint::new(at.x + rect.size.width, at.y);
            // SAFETY: The attributes hold a font and a colour, as the method expects.
            unsafe { ns(SEPARATOR).drawAtPoint_withAttributes(after, Some(&separator)) };
        }
    }
    objc2_app_kit::NSGraphicsContext::restoreGraphicsState_class();
}

/// The secondary label colour, or the label colour with increased contrast, where the secondary one stays below
/// 4.5:1 on the editor's background (E66).
fn text_color(view: &EditorTextView) -> Retained<NSColor> {
    use objc2_app_kit::NSAppearanceCustomization;
    let system = objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast();
    if system || crate::style::increased_contrast(&view.effectiveAppearance()) {
        paint::text()
    } else {
        paint::text_muted()
    }
}

/// Where each lens with a command is on screen, in the editor's coordinates, with what a click on it runs.
fn clickable(view: &EditorTextView) -> Vec<(NSRect, Rc<dyn Fn()>)> {
    let Ok(lenses) = view.ivars().added.lenses.try_borrow() else {
        return Vec::new();
    };
    if lenses.rows.is_empty() {
        return Vec::new();
    }
    let seen = view.visibleRect();
    let viewport = crate::viewport::seen(view);
    let mut found = Vec::new();
    for (place, fragment) in viewport.within(seen.origin.y, seen.origin.y + seen.size.height) {
        let Some((row, rects)) = layout(view, &lenses, fragment) else {
            continue;
        };
        for (part, rect) in lenses.rows[row].parts.iter().zip(rects) {
            if let Some(run) = &part.run {
                let rect = NSRect::new(
                    NSPoint::new(place.rect.origin.x + rect.origin.x, place.rect.origin.y + rect.origin.y),
                    rect.size,
                );
                found.push((rect, run.clone()));
            }
        }
    }
    found
}

fn contains(rect: NSRect, point: NSPoint) -> bool {
    point.x >= rect.origin.x
        && point.x < rect.origin.x + rect.size.width
        && point.y >= rect.origin.y
        && point.y < rect.origin.y + rect.size.height
}

/// The places of the lenses a click runs something on, for the pointing hand.
pub(crate) fn offers(view: &EditorTextView) -> Vec<NSRect> {
    clickable(view).into_iter().map(|(rect, _)| rect).collect()
}

/// Whether a click at `point` of the editor lands on a lens with a command.
pub(crate) fn hits(view: &EditorTextView, point: NSPoint) -> bool {
    clickable(view).iter().any(|(rect, _)| contains(*rect, point))
}

/// Runs the command of the lens under `point`; whether there was one.
pub(crate) fn click(view: &EditorTextView, point: NSPoint) -> bool {
    let Some(run) = clickable(view)
        .into_iter()
        .find_map(|(rect, run)| contains(rect, point).then_some(run))
    else {
        return false;
    };
    run();
    true
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;

#[cfg(test)]
mod tests {
    use ide_document::{Document, Edit};

    use super::*;

    fn row(line: usize) -> Row {
        Row {
            line,
            parts: vec![Part {
                title: format!("lens {line}"),
                run: None,
                width: 10.0,
            }],
        }
    }

    fn lines(rows: &[Row]) -> Vec<usize> {
        rows.iter().map(|row| row.line).collect()
    }

    #[test]
    fn rows_follow_lines_added_and_taken_above_them() {
        let mut document = Document::untitled("a\nb\nc\nd\n");
        let mut rows = vec![row(0), row(2), row(3)];
        let added = document
            .apply(Edit {
                range_utf16: 2..2,
                text: "x\ny\n".into(),
            })
            .unwrap();
        shift_rows(&mut rows, &added);
        assert_eq!(lines(&rows), [0, 4, 5]);
        let taken = document
            .apply(Edit {
                range_utf16: 2..10,
                text: String::new(),
            })
            .unwrap();
        shift_rows(&mut rows, &taken);
        assert_eq!(
            lines(&rows),
            [0, 1],
            "the line of the first row went, the second's line stays whole"
        );
        let joined = document
            .apply(Edit {
                range_utf16: 1..3,
                text: String::new(),
            })
            .unwrap();
        shift_rows(&mut rows, &joined);
        assert_eq!(lines(&rows), [0], "the edit took the line of the second row in");
        let typed = document
            .apply(Edit {
                range_utf16: 0..0,
                text: "z".into(),
            })
            .unwrap();
        shift_rows(&mut rows, &typed);
        assert_eq!(lines(&rows), [0], "typing within a line moves nothing");
    }

    #[test]
    fn paragraphs_next_to_each_other_make_one_run() {
        assert_eq!(joined(&[0..4, 4..9, 12..15]), [0..9, 12..15]);
        assert!(joined(&[]).is_empty());
    }

    #[test]
    fn lenses_of_one_line_share_its_row() {
        let part = |title: &str| Part {
            title: title.into(),
            run: None,
            width: 1.0,
        };
        let rows = merged(vec![
            (5, vec![part("b")]),
            (1, vec![part("a")]),
            (5, vec![part("c")]),
            (3, vec![]),
        ]);
        assert_eq!(lines(&rows), [1, 5]);
        let titles: Vec<&str> = rows[1].parts.iter().map(|p| p.title.as_str()).collect();
        assert_eq!(titles, ["b", "c"]);
    }
}
