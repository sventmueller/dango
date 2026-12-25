//! Text shown in the editor that is not in the file (E81): edit prediction's ghost text, inlay hints, the debugger's
//! values, diagnostics and blame. None of it enters the text, its undo or the saved file. At the end of a line it is
//! only drawn, by the layout fragment of its paragraph. In the middle of a line the last code point before it gets a
//! kern attribute as wide as the text, an attribute change without a text change or an undo step, and the fragment
//! draws into the gap. Where no character precedes it on its line, it goes to the line's end.

mod draw;
mod follow;
mod measure;
mod rotor;

use std::ops::Range;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, sel};
use objc2_app_kit::{
    NSColor, NSFontAttributeName, NSForegroundColorAttributeName, NSKernAttributeName, NSTextInputClient, NSTextStorage,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSRange, NSString, NSValue};

use super::view::EditorTextView;
use crate::followers::Turn;
use crate::util::{constant, with_editing};
use crate::view::Follower;
pub use crate::view::insets::{Action, Inset, Layer, Place, Shown};
use crate::view::insets::{Insets, Kerned};
#[cfg(feature = "selftest")]
use draw::fill;
use ide_ui_common::paint;

pub(crate) use draw::{click, click_gap, draw_fragment, offers, retarget, width_after_text};
pub use draw::{draw, hits, shown, tooltip};
use follow::follow;
pub(crate) use follow::shift;
pub(crate) use rotor::attach;
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

/// Room around an inset's text inside its box.
const MARGIN: f64 = 4.0;
/// The room a server's padding adds on one side.
const PADDING: f64 = 3.0;
/// Between the end of a line and the first inset after it, and between two insets there.
const END_GAP: f64 = 14.0;

/// The size of an inset's text for an editor whose text has `font_size`.
fn text_size(font_size: f64) -> f64 {
    super::style::beside_code(11.0, font_size)
}

/// The colour of an inset's text in `view`: the secondary label colour, the label colour itself with increased
/// contrast, where the secondary one stays below the 4.5:1 contrast that Apple's guidelines ask for on the box (E66).
fn text_color(view: &EditorTextView) -> Retained<NSColor> {
    use objc2_app_kit::NSAppearanceCustomization;
    let system = objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast();
    if system || forced_contrast() || super::style::increased_contrast(&view.effectiveAppearance()) {
        paint::text()
    } else {
        paint::text_muted()
    }
}

#[cfg(not(feature = "selftest"))]
fn forced_contrast() -> bool {
    false
}

fn attributes(font_size: f64, color: &NSColor) -> Retained<NSDictionary<NSString, AnyObject>> {
    NSDictionary::<NSString, AnyObject>::from_retained_objects(
        &[
            constant!(NSFontAttributeName),
            constant!(NSForegroundColorAttributeName),
        ],
        &[
            super::style::code_font(text_size(font_size)).into(),
            objc2::Message::retain(color).into(),
        ],
    )
}

/// The attributes of ghost text in an editor whose text has `font_size`.
fn ghost_attributes(font_size: f64) -> Retained<NSDictionary<NSString, AnyObject>> {
    NSDictionary::<NSString, AnyObject>::from_retained_objects(
        &[
            constant!(NSFontAttributeName),
            constant!(NSForegroundColorAttributeName),
        ],
        &[
            super::style::styled_code_font(font_size, super::style::Emphasis::ITALIC).into(),
            paint::text_muted().into(),
        ],
    )
}

/// The text an inset shows, its severity's symbol first.
fn shown_text(inset: &Inset) -> String {
    match inset.severity {
        Some(severity) => format!("{} {}", severity.symbol(), inset.text),
        None => inset.text.clone(),
    }
}

/// Shows `insets` for `layer` in `view`, in place of the ones it had.
pub fn set(view: &EditorTextView, layer: Layer, mut insets: Vec<Inset>) {
    if view.ivars().added.late_insets.waits() {
        follow(view, None);
    }
    let font_size = view.ivars().font_size.get();
    let attributes = attributes(font_size, &paint::text_muted());
    {
        let widths = &mut view.ivars().added.insets.borrow_mut().widths;
        for inset in &mut insets {
            inset.width = widths.of(inset, &attributes, font_size);
        }
    }
    insets.sort_by_key(|inset| inset.at);
    let (changed, line_ends) = {
        let state = view.ivars().added.insets.borrow();
        let old: &[Inset] = layer_insets(&state, layer).map_or(&[], Vec::as_slice);
        (
            measure::changed_span(old, &insets),
            measure::changed_line_ends(old, &insets),
        )
    };
    {
        let mut state = view.ivars().added.insets.borrow_mut();
        state.layers.retain(|(l, _)| *l != layer);
        if !insets.is_empty() {
            state.layers.push((layer, insets));
            state.layers.sort_by_key(|(l, _)| *l);
        }
        // Only the gaps of the insets that changed need a look; the others keep their kern.
        match &changed {
            Some(span) => {
                let swept = state.sweep.take();
                state.sweep =
                    Some(swept.map_or_else(|| span.clone(), |s| s.start.min(span.start)..s.end.max(span.end)));
            }
            None => state.full = true,
        }
    }
    settle(view);
    if let Some(span) = changed {
        redraw_text(view, span);
    }
    renew_paragraphs(view, &line_ends);
    view.ivars().around.overlay.redraw();
}

/// Has the text storage hand TextKit the paragraphs at `offsets` anew, one by one so that the lines between stay: TextKit
/// sizes the drawing of a paragraph only when it gets one, so an inset that comes or goes at the end of an unchanged
/// line would not show, or stay, until the line is edited.
fn renew_paragraphs(view: &EditorTextView, offsets: &[usize]) {
    let Some(storage) = view.storage() else { return };
    let length = storage.length();
    if offsets.is_empty() || length == 0 || view.hasMarkedText() {
        return;
    }
    for &at in offsets {
        let range = NSRange::new(at.min(length - 1), 1);
        with_editing(&storage, || {
            storage.edited_range_changeInLength(objc2_app_kit::NSTextStorageEditActions::EditedAttributes, range, 0);
        });
    }
}

/// Has TextKit lay out and draw the paragraphs of `span` again, which draw their insets.
fn redraw_text(view: &EditorTextView, span: Range<usize>) {
    let (Some(layout), Some(content)) = (view.textLayoutManager(), view.textContentStorage()) else {
        return;
    };
    let length = view.storage().map_or(0, |s| s.length());
    let start = objc2_app_kit::NSTextElementProvider::documentRange(&*content).location();
    let at = |offset: usize| content.locationFromLocation_withOffset(&start, isize::try_from(offset.min(length)).ok()?);
    let (Some(from), Some(to)) = (at(span.start), at(span.end)) else {
        return;
    };
    if let Some(range) =
        objc2_app_kit::NSTextRange::initWithLocation_endLocation(objc2_app_kit::NSTextRange::alloc(), &from, Some(&to))
    {
        layout.invalidateLayoutForRange(&range);
        crate::viewport::forget(view);
    }
}

/// Takes away everything `layer` shows in `view`.
pub fn clear(view: &EditorTextView, layer: Layer) {
    let had = view
        .ivars()
        .added
        .insets
        .borrow()
        .layers
        .iter()
        .any(|(l, _)| *l == layer);
    if had {
        set(view, layer, Vec::new());
    }
}

/// Shows the insets of `view` anew after its text changed its size, which their widths follow.
pub(crate) fn renew(view: &EditorTextView) {
    if view.ivars().added.late_insets.waits() {
        follow(view, None);
    }
    let layers: Vec<Layer> = view
        .ivars()
        .added
        .insets
        .borrow()
        .layers
        .iter()
        .map(|(l, _)| *l)
        .collect();
    for layer in layers {
        let insets = of(view, layer);
        clear(view, layer);
        set(view, layer, insets);
    }
}

/// What `layer` shows in `view` now.
pub fn of(view: &EditorTextView, layer: Layer) -> Vec<Inset> {
    view.ivars()
        .added
        .insets
        .borrow()
        .layers
        .iter()
        .find(|(l, _)| *l == layer)
        .map(|(_, insets)| insets.clone())
        .unwrap_or_default()
}

/// The code point before UTF-16 offset `at` that a gap there kerns, and `at` moved to the end of the grapheme it lies
/// in; `None` where no character precedes it on its line.
/// A grapheme of several code points, such as a letter with a combining mark or an emoji with a modifier, falls back
/// too: TextKit 2 ignores a kern on its last code point (R14), and a kern anywhere else would sit inside it.
fn anchor(
    units: impl Fn(usize) -> u16,
    grapheme: impl Fn(usize) -> Range<usize>,
    at: usize,
    length: usize,
) -> Option<(Range<usize>, usize)> {
    if at == 0 || at > length {
        return None;
    }
    let at = if at < length {
        let around = grapheme(at);
        if around.start < at { around.end } else { at }
    } else {
        at
    };
    let before = units(at - 1);
    if before == u16::from(b'\n') || before == u16::from(b'\r') {
        return None;
    }
    let low = (0xDC00..=0xDFFF).contains(&before);
    let start = if low && at >= 2 && (0xD800..=0xDBFF).contains(&units(at - 2)) {
        at - 2
    } else {
        at - 1
    };
    (grapheme(start).start == start).then_some((start..at, at))
}

/// Whether an inline inset at UTF-16 offset `at` of `view` gets a gap of its line, rather than going to the line's end.
#[cfg(feature = "prediction")]
pub(crate) fn gap_possible(view: &EditorTextView, at: usize) -> bool {
    let Some(storage) = view.storage() else {
        return false;
    };
    let string = storage.string();
    let units = |i: usize| string.characterAtIndex(i);
    let grapheme = |i: usize| {
        let range = string.rangeOfComposedCharacterSequenceAtIndex(i);
        range.location..range.location + range.length
    };
    anchor(units, grapheme, at, string.length()).is_some()
}

/// Where an inset shows, before drawing.
#[derive(Debug, Clone, PartialEq)]
enum Spot {
    /// In a gap after the code point `anchor`, which is kerned.
    Gap { anchor: Range<usize> },
    /// After the end of a line, whose content ends at this UTF-16 offset.
    End { line_end: usize },
}

#[derive(Debug, Clone)]
struct Placed {
    layer: Layer,
    index: usize,
    spot: Spot,
    width: f64,
    ghost: bool,
}

/// The UTF-16 offset where the content of the line holding `at` ends, before its line break.
fn line_end(view: &EditorTextView, at: usize) -> usize {
    let document = view.document();
    let text = document.text();
    let Ok(byte) = text.utf16_to_byte(at.min(text.len_utf16())) else {
        return text.len_utf16();
    };
    text.line_content(text.line_of(byte))
        .and_then(|content| text.byte_to_utf16(content.end).ok())
        .unwrap_or_else(|| text.len_utf16())
}

/// Where each inset of `state` whose offset lies in `window` shows in the text `string`.
fn resolve(view: &EditorTextView, state: &Insets, string: &NSString, window: &Range<usize>) -> Vec<Placed> {
    let length = string.length();
    let units = |i: usize| string.characterAtIndex(i);
    let grapheme = |i: usize| {
        let range = string.rangeOfComposedCharacterSequenceAtIndex(i);
        range.location..range.location + range.length
    };
    let mut placed = Vec::new();
    for (layer, insets) in &state.layers {
        let first = insets.partition_point(|inset| inset.at < window.start);
        let last = insets.partition_point(|inset| inset.at <= window.end);
        for (index, inset) in insets.iter().enumerate().take(last).skip(first) {
            let gap = match inset.place {
                Place::Inline => anchor(units, grapheme, inset.at, length),
                Place::LineEnd => None,
            };
            let spot = match gap {
                Some((anchor, _)) => Spot::Gap { anchor },
                None => Spot::End {
                    line_end: line_end(view, inset.at),
                },
            };
            placed.push(Placed {
                layer: *layer,
                index,
                spot,
                width: inset.width,
                ghost: inset.ghost,
            });
        }
    }
    placed
}

/// The kern each gap needs, ordered by place: the widths of its insets together.
fn wanted(placed: &[Placed]) -> Vec<Kerned> {
    let mut gaps: Vec<(Range<usize>, f64, bool)> = placed
        .iter()
        .filter_map(|place| match &place.spot {
            Spot::Gap { anchor } => Some((anchor.clone(), place.width, place.ghost)),
            Spot::End { .. } => None,
        })
        .collect();
    gaps.sort_by_key(|(range, _, _)| (range.start, range.end));
    let mut kerns: Vec<Kerned> = Vec::with_capacity(gaps.len());
    for (range, width, ghost) in gaps {
        match kerns.last_mut() {
            Some(last) if last.range == range => {
                last.width += width;
                last.left |= ghost;
            }
            _ => kerns.push(Kerned {
                range,
                width,
                left: ghost,
            }),
        }
    }
    kerns
}

/// The kern on `range` in `kerns`, which is ordered by place.
fn find_kern<'a>(kerns: &'a [Kerned], range: &Range<usize>) -> Option<&'a Kerned> {
    let index = kerns.partition_point(|k| (k.range.start, k.range.end) < (range.start, range.end));
    kerns.get(index).filter(|k| k.range == *range)
}

/// The stretches inside `range` that carry a kern attribute.
fn kerned_in(storage: &NSTextStorage, range: Range<usize>) -> Vec<Range<usize>> {
    let end = range.end.min(storage.length());
    let key = constant!(NSKernAttributeName);
    let mut found = Vec::new();
    let mut at = range.start;
    while at < end {
        let mut effective = NSRange::new(at, 0);
        let limit = NSRange::new(at, end - at);
        // SAFETY: The index lies inside the limit, which lies inside the text; `effective` is a valid range to fill.
        let value =
            unsafe { storage.attribute_atIndex_longestEffectiveRange_inRange(key, at, &raw mut effective, limit) };
        let next = (effective.location + effective.length).max(at + 1);
        if value.is_some() {
            found.push(effective.location..next);
        }
        at = next;
    }
    found
}

/// Puts the kern attributes where the gaps are now, and takes them from text an edit gave them to by inheritance.
/// After an edit only the gaps near it are looked at; the others moved with the text. Waits while an input method has
/// marked text, which an attribute change would disturb.
pub fn settle(view: &EditorTextView) {
    if view.hasMarkedText() {
        view.later(sel!(ideInsets), 0.1);
        return;
    }
    let Some(storage) = view.storage() else { return };
    let insets = &view.ivars().added.insets;
    let length = storage.length();
    let (sweep, window) = {
        let Ok(mut state) = insets.try_borrow_mut() else {
            view.later(sel!(ideInsets), 0.0);
            return;
        };
        let sweep = state.sweep.take();
        let window = if std::mem::take(&mut state.full) || state.kerned.is_empty() {
            0..length
        } else {
            match &sweep {
                Some(sweep) => sweep.start.saturating_sub(2)..(sweep.end + 2).min(length),
                None => return,
            }
        };
        (sweep, window)
    };
    let wanted: Vec<Kerned> = wanted(&resolve(view, &insets.borrow(), &storage.string(), &window))
        .into_iter()
        .filter(|k| k.range.end <= length)
        .collect();
    let inside = |k: &Kerned| k.range.start >= window.start && k.range.start <= window.end;
    let mut kerned = std::mem::take(&mut insets.borrow_mut().kerned);
    kerned.sort_by_key(|k| (k.range.start, k.range.end));
    let old: Vec<Kerned> = kerned.iter().filter(|k| inside(k)).cloned().collect();
    kerned.retain(|k| !inside(k));
    let mut remove: Vec<Range<usize>> = old
        .iter()
        .filter(|k| find_kern(&wanted, &k.range) != Some(k) && k.range.end <= length)
        .map(|k| k.range.clone())
        .collect();
    if let Some(sweep) = sweep {
        let widened = sweep.start.saturating_sub(1)..(sweep.end + 1).min(length);
        remove.extend(
            kerned_in(&storage, widened)
                .into_iter()
                .filter(|r| find_kern(&wanted, r).is_none()),
        );
    }
    remove.sort_by_key(|r| r.start);
    // TextKit asks for the insets while it takes the attributes, so none of them is borrowed here.
    apply(&storage, &remove, &wanted, &old);
    kerned.extend(wanted);
    kerned.sort_by_key(|k| (k.range.start, k.range.end));
    publish(view, &kerned);
    insets.borrow_mut().kerned = kerned;
    strip_typing(view);
    view.ivars().around.overlay.redraw();
}

/// Takes the kern from `remove` and puts it on what `wanted` has that `old` lacks or `remove` touched.
fn apply(storage: &NSTextStorage, remove: &[Range<usize>], wanted: &[Kerned], old: &[Kerned]) {
    let touched = |k: &Kerned| {
        let index = remove.partition_point(|r| r.end <= k.range.start);
        remove.get(index).is_some_and(|r| r.start < k.range.end)
    };
    let add: Vec<&Kerned> = wanted
        .iter()
        .filter(|k| find_kern(old, &k.range) != Some(k) || touched(k))
        .collect();
    if remove.is_empty() && add.is_empty() {
        return;
    }
    let key = constant!(NSKernAttributeName);
    with_editing(storage, || {
        for range in remove {
            storage.removeAttribute_range(key, NSRange::new(range.start, range.end - range.start));
        }
        for kern in add {
            let range = NSRange::new(kern.range.start, kern.range.end - kern.range.start);
            // SAFETY: The kern key takes a number.
            unsafe { storage.addAttribute_value_range(key, &NSNumber::new_f64(kern.width), range) };
        }
    });
}

/// The insets stay on their places; after a restart each comes back from where it came from.
pub(crate) const PLACED: Follower =
    Follower::each(ide_core::signpost::name!("edit: insets"), Turn::Track, shift).restarting(start_over);

fn start_over(view: &EditorTextView) {
    for layer in [Layer::Inlay, Layer::Diagnostics, Layer::Blame] {
        clear(view, layer);
    }
    reset(view);
}

/// The text of `view` was put in whole, without its attributes: every gap needs its kern again.
fn reset(view: &EditorTextView) {
    {
        let Ok(mut state) = view.ivars().added.insets.try_borrow_mut() else {
            crate::editors::once_free(view, reset);
            return;
        };
        state.kerned.clear();
        state.full = true;
    }
    settle(view);
}

/// `attributes` without a kern and without the room of a code lens's line, when they have either: text typed after a
/// gap must not open a gap of its own, nor a line typed after a lens's line make room above it.
pub(crate) fn without_kern(
    attributes: &NSDictionary<NSString, AnyObject>,
) -> Option<Retained<NSDictionary<NSString, AnyObject>>> {
    let key = constant!(NSKernAttributeName);
    let paragraph = constant!(objc2_app_kit::NSParagraphStyleAttributeName);
    let unspaced = attributes
        .objectForKey(paragraph)
        .and_then(|style| crate::lenses::unspaced(&style));
    if attributes.objectForKey(key).is_none() && unspaced.is_none() {
        return None;
    }
    let copy = objc2_foundation::NSMutableDictionary::dictionaryWithDictionary(attributes);
    copy.removeObjectForKey(key);
    if let Some(style) = unspaced {
        copy.insert(paragraph, &*style);
    }
    Some(copy.into_super())
}

/// Takes a kern out of the typing attributes of `view`, which AppKit copies from the character before the caret.
pub(crate) fn strip_typing(view: &EditorTextView) {
    if let Some(clean) = without_kern(&view.typingAttributes()) {
        // SAFETY: The dictionary holds the attributes the view had, which are valid typing attributes.
        unsafe { view.setTypingAttributes(&clean) };
    }
}

fn layer_insets(state: &Insets, layer: Layer) -> Option<&Vec<Inset>> {
    state.layers.iter().find(|(l, _)| *l == layer).map(|(_, insets)| insets)
}

/// Tells the layout manager of `view` where the gaps are, by the offset after each and its width.
fn publish(view: &EditorTextView, kerned: &[Kerned]) {
    let Some(layout) = view.textLayoutManager() else {
        return;
    };
    if let Ok(gaps) = layout.downcast::<crate::gaps::GapLayoutManager>() {
        *gaps.ivars().gaps.borrow_mut() = kerned
            .iter()
            .map(|k| (k.range.end, k.width, k.left))
            .collect::<Vec<_>>()
            .into();
    }
}

/// `rects` of the characters in `range`, which the find bar marks, without the gaps at their ends.
pub(crate) fn beside_gaps(
    view: &EditorTextView,
    range: NSRange,
    rects: Retained<NSArray<NSValue>>,
) -> Option<Retained<NSArray<NSValue>>> {
    let gaps = view
        .textLayoutManager()?
        .downcast::<crate::gaps::GapLayoutManager>()
        .ok()?
        .ivars()
        .gaps
        .borrow()
        .clone();
    let (from, to) = (
        range.location.cast_signed(),
        (range.location + range.length).cast_signed(),
    );
    let last = rects.count().checked_sub(1)?;
    let moved: Vec<Retained<NSValue>> = (rects.iter().enumerate())
        .map(|(index, rect)| {
            let from = if index == 0 { from } else { -1 };
            let to = if index == last { to } else { from };
            (rect.get_rect()).map_or(rect, |rect| {
                NSValue::new(crate::gaps::caret_right_of_gap(&gaps, rect, from, to))
            })
        })
        .collect();
    Some(NSArray::from_retained_slice(&moved))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    /// Grapheme bounds as NSString gives them for the texts below: a base with its combining mark, and an emoji with
    /// its skin tone modifier, each count as one.
    fn graphemes(text: &str) -> impl Fn(usize) -> Range<usize> {
        let clusters: Vec<Range<usize>> = match text {
            "e\u{301}x" => vec![0..2, 2..3],
            "👍🏽y" => vec![0..4, 4..5],
            "😀y" => vec![0..2, 2..3],
            _ => vec![],
        };
        move |i| clusters.iter().find(|r| r.contains(&i)).cloned().unwrap_or(i..i + 1)
    }

    fn anchor_in(text: &str, at: usize) -> Option<(Range<usize>, usize)> {
        let u = units(text);
        anchor(|i| u[i], graphemes(text), at, u.len())
    }

    #[test]
    fn a_gap_kerns_the_code_point_before_it() {
        assert_eq!(anchor_in("let x = 1;", 5), Some((4..5, 5)));
    }

    #[test]
    fn nothing_precedes_the_start_of_a_line_or_an_empty_text() {
        assert_eq!(anchor_in("", 0), None);
        assert_eq!(anchor_in("abc", 0), None);
        assert_eq!(anchor_in("ab\ncd", 3), None);
        assert_eq!(anchor_in("ab\r\ncd", 4), None);
    }

    #[test]
    fn the_kern_sits_on_a_grapheme_of_one_code_point_only() {
        let text = "e\u{301}x";
        assert_eq!(
            anchor_in(text, 2),
            None,
            "a letter with a combining mark goes to the line's end"
        );
        assert_eq!(
            anchor_in(text, 1),
            None,
            "inside a grapheme moves to its end, which falls back too"
        );
        let emoji = "👍🏽y";
        assert_eq!(
            anchor_in(emoji, 4),
            None,
            "an emoji with its modifier goes to the line's end"
        );
        assert_eq!(anchor_in(emoji, 1), None, "never between the halves of a pair");
        assert_eq!(
            anchor_in("😀y", 2),
            Some((0..2, 2)),
            "a lone emoji is one code point, both halves kerned"
        );
        assert_eq!(anchor_in("😀y", 1), Some((0..2, 2)));
    }
}
