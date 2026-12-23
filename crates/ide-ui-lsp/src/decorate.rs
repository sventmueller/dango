//! What the server adds to the look of the text: semantic token colours over the lexer's, as TextKit 2 rendering
//! attributes that leave the text storage, its undo and the lexer's colours alone, set for the lines on screen; and
//! diagnostics as wavy lines in a view over the text, placed by TextKit 2's segment geometry, since TextKit 2 draws
//! no underline from a rendering attribute.

use std::collections::BTreeMap;
use std::ops::Range;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;

use ide_document::{Change, Text, Unit};
use ide_lsp::SemanticTokens;
use ide_lsp::lsp_types::{Diagnostic, DiagnosticSeverity, NumberOrString};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, Bool};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAffineTransformNSAppKitAdditions, NSBezierPath, NSColor, NSForegroundColorAttributeName,
    NSTextContainer, NSTextLayoutManagerSegmentOptions, NSTextLayoutManagerSegmentType, NSTextRange, NSView,
    NSWindowOrderingMode,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect};
use splat_markdown::highlight::Token;

use self::blocks::{Blocks, Ranged};
use super::ViewState;
use crate::editor::Editor;
use ide_ui_common::constant;
use ide_ui_common::text_view::text_range;
use ide_ui_common::util::main_soon;

/// How serious a diagnostic is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Hint,
    Info,
    Warning,
    Error,
}

impl Severity {
    fn of(diagnostic: &Diagnostic) -> Severity {
        match diagnostic.severity {
            Some(DiagnosticSeverity::WARNING) => Severity::Warning,
            Some(DiagnosticSeverity::INFORMATION) => Severity::Info,
            Some(DiagnosticSeverity::HINT) => Severity::Hint,
            _ => Severity::Error,
        }
    }

    /// The symbol that tells the severity apart without its colour (E101).
    pub fn symbol(self) -> &'static str {
        match self {
            Severity::Error => "✕",
            Severity::Warning => "⚠",
            Severity::Info => "ℹ",
            Severity::Hint => "·",
        }
    }

    /// The severity as VoiceOver says it.
    pub fn name(self) -> &'static str {
        match self {
            Severity::Error => splat_i18n::t("Fehler"),
            Severity::Warning => splat_i18n::t("Warnung"),
            Severity::Info => splat_i18n::t("Information"),
            Severity::Hint => splat_i18n::t("Hinweis"),
        }
    }

    /// The system colour its marks and symbols show in.
    pub fn color(self) -> Retained<NSColor> {
        match self {
            Severity::Error => NSColor::systemRedColor(),
            Severity::Warning => NSColor::systemOrangeColor(),
            Severity::Info => NSColor::systemBlueColor(),
            Severity::Hint => NSColor::tertiaryLabelColor(),
        }
    }
}

/// A diagnostic where it is in the document now, in UTF-16 code units.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Mark {
    pub(crate) range: Range<usize>,
    pub(crate) severity: Severity,
    pub(crate) message: String,
    /// As the server sent it, for the code actions of its place.
    pub(crate) diagnostic: Diagnostic,
    /// The slot of the server that sent it, which replaces only its own (E140).
    pub(crate) source: u64,
}

impl Ranged for Mark {
    fn range(&self) -> &Range<usize> {
        &self.range
    }

    fn each_range(&mut self, mut f: impl FnMut(&mut Range<usize>)) {
        f(&mut self.range);
    }
}

/// A stretch the server gave a colour of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Painted {
    /// The stretch, in UTF-16 offsets of the document.
    pub range: Range<usize>,
    /// The palette colour it shows in.
    pub token: Token,
}

impl Ranged for Painted {
    fn range(&self) -> &Range<usize> {
        &self.range
    }

    fn each_range(&mut self, mut f: impl FnMut(&mut Range<usize>)) {
        f(&mut self.range);
    }
}

/// The palette colour of a semantic token type; variables, parameters and, where the editor's lexer colours the text
/// (`lexed`), its keywords, strings, numbers and comments keep their look.
fn token_of(kind: &str, lexed: bool) -> Option<Token> {
    Some(match kind {
        "type" | "class" | "struct" | "enum" | "interface" | "typeParameter" | "typeAlias" | "union" | "trait"
        | "builtinType" | "namespace" | "selfTypeKeyword" => Token::Url,
        "function" | "method" => Token::Math,
        "macro" | "decorator" | "attribute" | "derive" => Token::Html,
        "enumMember" | "constParameter" => Token::LinkText,
        "keyword" if !lexed => Token::Keyword,
        "string" | "regexp" if !lexed => Token::String,
        "number" if !lexed => Token::Number,
        "comment" if !lexed => Token::Comment,
        _ => return None,
    })
}

/// Moves `range` with an edit; `false` when the edit touched it.
pub fn follow(range: &mut Range<usize>, change: &Change) -> bool {
    change.carry(range)
}

/// What of the colours on screen edits and scrolling left stale since they were last painted.
#[derive(Debug, Default)]
pub(crate) struct Repaint {
    /// The text the edits touched, with the tokens they took from it. TextKit 2 moves the rendering attributes around
    /// it with the text, so the rest stays right.
    edited: Option<Range<usize>>,
    /// Other lines came on screen.
    pub(crate) screen: bool,
}

/// `a` and `b` together, with what lies between them.
fn union(a: Option<Range<usize>>, b: Range<usize>) -> Range<usize> {
    a.map_or_else(|| b.clone(), |a| a.start.min(b.start)..a.end.max(b.end))
}

/// Keeps diagnostics and colours on their text while the user types, until the server sends new ones.
pub(crate) fn shift(state: &mut ViewState, change: &Change) {
    let old = &change.utf16;
    shift_marks(&mut state.marks, change);
    arriving::edited(&mut state.arriving, change);
    let moved = state.repaint.edited.take().map(|mut range| {
        follow(&mut range, change);
        range
    });
    let mut edited = union(moved, old.start..old.start + change.text_utf16);
    state.tokens.shift(change, |painted| {
        let taken = painted.range.end > old.start && painted.range.start < old.end;
        follow(&mut painted.range, change);
        if taken {
            edited = union(Some(edited.clone()), painted.range.clone());
        }
        !taken
    });
    state.repaint.edited = Some(edited);
    // An edit within one line leaves every diagnostic on its line, so their lines need not be found again.
    let within_line = change.start.line == change.old_end.line && change.start.line == change.new_end.line;
    state.line_marks = state
        .line_marks
        .take()
        .filter(|(seen, _)| within_line && seen.get() + 1 == change.revision.get())
        .map(|(_, lines)| (change.revision, lines));
}

/// Moves `marks` with an edit.
fn shift_marks(marks: &mut Blocks<Mark>, change: &Change) {
    marks.shift(change, |mark| {
        follow(&mut mark.range, change);
        true
    });
}

/// The tokens of `state` that reach into `range`, with their ranges where their text is now.
pub(crate) fn painted_in(state: &ViewState, range: &Range<usize>) -> Vec<Painted> {
    overlapping(&state.tokens.near(range), range).to_vec()
}

/// The tokens of `tokens`, ordered by place and apart from each other, that reach into `range`.
fn overlapping<'a>(tokens: &'a [Painted], range: &Range<usize>) -> &'a [Painted] {
    let mut first = tokens.partition_point(|p| p.range.start < range.start);
    while first > 0 && tokens[first - 1].range.end > range.start {
        first -= 1;
    }
    let last = tokens.partition_point(|p| p.range.start < range.end).max(first);
    &tokens[first..last]
}

/// Shows `diagnostics` of the server of slot `source` in `view`, in place of what that server sent before; the other
/// servers' stay.
pub(crate) fn set_diagnostics_from(view: &dyn Editor, source: u64, diagnostics: &[Diagnostic]) {
    let marks = marks_of(view.document().text(), source, diagnostics);
    view.lsp().borrow_mut().arriving.forget(source);
    show_marks(view, source, marks, None);
}

/// `diagnostics` of the server of slot `source` as marks on `text`, ordered as the view keeps them.
fn marks_of(text: &Text, source: u64, diagnostics: &[Diagnostic]) -> Vec<Mark> {
    let mut marks: Vec<Mark> = diagnostics
        .iter()
        .map(|d| {
            let code = match &d.code {
                Some(NumberOrString::String(code)) => format!(" [{code}]"),
                Some(NumberOrString::Number(code)) => format!(" [{code}]"),
                None => String::new(),
            };
            Mark {
                range: super::text::range(text, d.range),
                severity: Severity::of(d),
                message: format!("{}{code}", d.message),
                diagnostic: d.clone(),
                source,
            }
        })
        .collect();
    sort_marks(&mut marks);
    marks
}

fn sort_marks(marks: &mut [Mark]) {
    marks.sort_by_key(|m| (m.range.start, std::cmp::Reverse(m.severity)));
}

/// Shows `marks` of the server of slot `source`, ordered by `sort_marks`, in place of what it sent before; `lines`
/// are their lines, if they were found for the text as it is.
fn show_marks(view: &dyn Editor, source: u64, marks: Vec<Mark>, lines: Option<LineMarks>) {
    // A server sends its list again after each edit, mostly unchanged, and painting the screen anew costs milliseconds.
    let old = std::mem::take(&mut view.lsp().borrow_mut().marks).into_vec();
    if same_marks(&old, source, &marks) {
        view.lsp().borrow_mut().marks = old.into();
        return;
    }
    let mut marks = replaced(old, source, marks);
    // The other servers' marks follow the new ones in order, which the stable sort merges in one pass.
    sort_marks(&mut marks);
    let alone = marks.iter().all(|m| m.source == source);
    let revision = view.document().revision();
    {
        let mut state = view.lsp().borrow_mut();
        state.marks = marks.into();
        state.line_marks = lines.filter(|_| alone).map(|lines| (revision, Rc::new(lines)));
    }
    // The colours do not depend on the marks, which the squiggles' overlay draws; painting them again took milliseconds.
    redraw_squiggles(view);
    view.redraw_gutter();
    view.diagnostics_changed();
    super::status::refresh(view);
    super::actions::diagnostics_changed(view);
}

/// The stretches `tokens` colour in `text`, the text they were computed for, which the editor's lexer colours when
/// `lexed`; decoding the tokens of a long document takes a while, so it runs off the main thread.
pub(crate) fn painted(text: &Text, tokens: &SemanticTokens, lexed: bool) -> Vec<Painted> {
    let mut line_start = (u32::MAX, 0usize);
    tokens
        .tokens
        .iter()
        .filter_map(|token| {
            let kind = token_of(tokens.kind(token)?, lexed)?;
            if line_start.0 != token.line {
                let line = usize::try_from(token.line).ok()?;
                let byte = text.offset(line, 0, Unit::Utf16).ok()?;
                line_start = (token.line, text.byte_to_utf16(byte).ok()?);
            }
            let start = line_start.1 + usize::try_from(token.start).ok()?;
            let end = start + usize::try_from(token.length).ok()?;
            Some(Painted {
                range: start..end.min(text.len_utf16()),
                token: kind,
            })
        })
        .collect()
}

/// Shows `painted`, the server's colours for the document as it is: only the lines on screen whose colours changed,
/// and those edits and scrolling left stale, are painted and drawn again.
pub(crate) fn set_tokens(view: &dyn Editor, painted: Vec<Painted>) {
    let visible = view.visible_utf16();
    let (changed, due) = {
        let mut state = view.lsp().borrow_mut();
        let old = &state.tokens;
        let same = old.len() == painted.len() && old.iter().zip(&painted).all(|(o, n)| o.resolved() == *n);
        let changed = (!same).then(|| changed_within(&old.near(&visible), &painted, &visible));
        state.tokens = painted.into();
        (changed, std::mem::take(&mut state.repaint))
    };
    let stale = if due.screen {
        Some(visible.clone())
    } else {
        due.edited
            .map(|edited| edited.start.max(visible.start)..edited.end.min(visible.end))
            .filter(|range| !range.is_empty())
    };
    for range in [stale, changed.clone().flatten()].into_iter().flatten() {
        paint_range(view, &range);
        view.redraw_text(&range);
    }
    finish_paint(view);
    if changed.is_some() {
        view.redraw_minimap();
    }
}

/// The stretch of `visible` in which `old` and `new` colour differently, if they do there.
fn changed_within(old: &[Painted], new: &[Painted], visible: &Range<usize>) -> Option<Range<usize>> {
    let (old, new) = (overlapping(old, visible), overlapping(new, visible));
    let front = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    if front == old.len() && front == new.len() {
        return None;
    }
    let back = old[front..]
        .iter()
        .rev()
        .zip(new[front..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let differing = || old[front..old.len() - back].iter().chain(&new[front..new.len() - back]);
    let start = differing().map(|p| p.range.start).min()?;
    let end = differing().map(|p| p.range.end).max()?;
    Some(start.max(visible.start)..end.min(visible.end)).filter(|range| !range.is_empty())
}

/// Whether the marks of `source` among `old` are `new`, in the same order.
fn same_marks(old: &[Mark], source: u64, new: &[Mark]) -> bool {
    let mut kept = old.iter().filter(|m| m.source == source);
    new.iter().all(|mark| kept.next() == Some(mark)) && kept.next().is_none()
}

/// The marks of `old` from other servers than `source` with `new`, the marks `source` sends now (E140).
fn replaced(old: Vec<Mark>, source: u64, mut new: Vec<Mark>) -> Vec<Mark> {
    new.extend(old.into_iter().filter(|m| m.source != source));
    new
}

/// The diagnostics of at least `Info` by the line they start on: the start of the line's most serious one and every
/// message of the line with its severity, the most serious first.
pub fn line_messages(view: &dyn Editor) -> BTreeMap<usize, (usize, Vec<(Severity, String)>)> {
    let state = view.lsp().borrow();
    let document = view.document();
    let text = document.text();
    let mut lines: BTreeMap<usize, (usize, Vec<(Severity, String)>)> = BTreeMap::new();
    for placed in state.marks.iter().filter(|m| m.item.severity >= Severity::Info) {
        let (start, mark) = (placed.range().start, placed.item);
        let Ok(byte) = text.utf16_to_byte(start.min(text.len_utf16())) else {
            continue;
        };
        let entry = lines.entry(text.line_of(byte)).or_insert_with(|| (start, Vec::new()));
        if entry.1.first().is_none_or(|(top, _)| mark.severity > *top) {
            entry.0 = start;
        }
        entry.1.push((mark.severity, mark.message.clone()));
    }
    for (_, messages) in lines.values_mut() {
        messages.sort_by_key(|(severity, _)| std::cmp::Reverse(*severity));
    }
    lines
}

/// The diagnostics of at least `Info` by the line they start on, with the most serious one's severity and every
/// message.
pub(crate) type LineMarks = BTreeMap<usize, (Severity, String)>;

/// The diagnostics by the line they start on, the most serious first, for the line number column and the minimap;
/// found once per revision of the document and set of diagnostics.
pub fn line_marks(view: &dyn Editor) -> Rc<LineMarks> {
    let revision = view.document().revision();
    if let Some((seen, lines)) = &view.lsp().borrow().line_marks
        && *seen == revision
    {
        return lines.clone();
    }
    let lines = Rc::new(find_line_marks(view));
    view.lsp().borrow_mut().line_marks = Some((revision, lines.clone()));
    lines
}

fn find_line_marks(view: &dyn Editor) -> LineMarks {
    let state = view.lsp().borrow();
    let marks = state.marks.iter().map(|placed| (placed.range().start, placed.item));
    lines_of_marks(view.document().text(), marks)
}

/// `marks`, each with where it starts, ordered by `sort_marks`, by the line of `text` they start on.
fn lines_of_marks<'a>(text: &Text, marks: impl Iterator<Item = (usize, &'a Mark)>) -> LineMarks {
    let mut lines = LineMarks::new();
    for (start, mark) in marks.filter(|(_, m)| m.severity >= Severity::Info) {
        let Ok(byte) = text.utf16_to_byte(start.min(text.len_utf16())) else {
            continue;
        };
        let entry = lines
            .entry(text.line_of(byte))
            .or_insert_with(|| (mark.severity, String::new()));
        entry.0 = entry.0.max(mark.severity);
        if !entry.1.is_empty() {
            entry.1.push('\n');
        }
        entry.1.push_str(&mark.message);
    }
    lines
}

/// Sets the colours of the lines on screen from the view's tokens and redraws its diagnostics.
pub fn paint(view: &dyn Editor) {
    let visible = view.visible_utf16();
    view.lsp().borrow_mut().repaint = Repaint::default();
    paint_range(view, &visible);
    finish_paint(view);
}

/// Paints what edits or scrolling left stale since the last painting: the lines on screen after scrolling, only the
/// edited text on screen after typing.
pub fn paint_due(view: &dyn Editor) {
    let due = std::mem::take(&mut view.lsp().borrow_mut().repaint);
    let visible = view.visible_utf16();
    if due.screen {
        paint_range(view, &visible);
    } else if let Some(edited) = due.edited {
        let range = edited.start.max(visible.start)..edited.end.min(visible.end);
        if !range.is_empty() {
            paint_range(view, &range);
        }
    }
    finish_paint(view);
}

/// Sets the colours of `range` from the editor's own colours and the view's tokens over them.
fn paint_range(view: &dyn Editor, range: &Range<usize>) {
    view.paint_under_server(range);
    paint_tokens(view, range);
}

/// Paints the view's tokens over `range` again, after the editor painted its own colours there.
pub fn paint_tokens(view: &dyn Editor, range: &Range<usize>) {
    let (Some(layout), Some(content)) = (view.textLayoutManager(), view.textContentStorage()) else {
        return;
    };
    let Ok(state) = view.lsp().try_borrow() else {
        let serial = view.serial();
        main_soon(move || {
            if let Some(view) = crate::host::find_editor(serial) {
                paint(&*view);
            }
        });
        return;
    };
    let foreground = constant!(NSForegroundColorAttributeName);
    for painted in overlapping(&state.tokens.near(range), range) {
        if let Some(range) = text_range(&content, &painted.range) {
            let color: Retained<AnyObject> = crate::host::palette_color(painted.token).into();
            // SAFETY: The value of the foreground colour attribute is a colour.
            unsafe { layout.addRenderingAttribute_value_forTextRange(foreground, Some(&color), &range) };
        }
    }
}

fn finish_paint(view: &dyn Editor) {
    view.paint_found();
    redraw_squiggles(view);
}

fn redraw_squiggles(view: &dyn Editor) {
    if let Some(overlay) = view.lsp().borrow().squiggles.as_ref().and_then(Weak::load) {
        overlay.setNeedsDisplay(true);
    }
}

/// Moves the diagnostics' overlay of `view` over the part on screen.
pub fn follow_squiggles(view: &dyn Editor) {
    let Some(overlay) = view.lsp().borrow().squiggles.as_ref().and_then(Weak::load) else {
        return;
    };
    let seen = view.visibleRect();
    if overlay.frame() != seen {
        overlay.setFrame(seen);
        overlay.setNeedsDisplay(true);
    }
}

pub(crate) struct SquiggleIvars {
    /// The editor it covers, by its serial.
    editor: crate::EditorSerial,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `Squiggles` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDESquiggles"]
    #[ivars = SquiggleIvars]
    pub(crate) struct Squiggles;

    unsafe impl NSObjectProtocol for Squiggles {}

    impl Squiggles {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> Option<Retained<NSView>> {
            None
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            ide_ui_common::util::guarded((), || self.draw(dirty));
        }
    }
);

impl Squiggles {
    /// The overlay of `editor`, covering the part on screen, which keeps its layer small in a long text.
    pub(crate) fn attach(editor: &dyn Editor) {
        let this = Squiggles::alloc(crate::editor::marker(editor)).set_ivars(SquiggleIvars {
            editor: editor.serial(),
        });
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        let this: Retained<Squiggles> = unsafe { msg_send![super(this), initWithFrame: editor.visibleRect()] };
        this.setAccessibilityElement(false);
        editor.addSubview_positioned_relativeTo(&this, NSWindowOrderingMode::Above, None);
        editor.lsp().borrow_mut().squiggles = Some(Weak::from(&*this));
    }

    fn draw(&self, dirty: NSRect) {
        let Some(editor) = crate::host::find_editor(self.ivars().editor) else {
            return;
        };
        let (Some(layout), Some(content)) = (editor.textLayoutManager(), editor.textContentStorage()) else {
            return;
        };
        // What follows draws in the editor's coordinates, of which the overlay shows the part on screen.
        let shift = self.frame().origin;
        let transform = objc2_foundation::NSAffineTransform::transform();
        transform.translateXBy_yBy(-shift.x, -shift.y);
        transform.concat();
        let dirty = NSRect::new(
            NSPoint::new(dirty.origin.x + shift.x, dirty.origin.y + shift.y),
            dirty.size,
        );
        let origin = editor.textContainerOrigin();
        let visible = editor.visible_utf16();
        let length = editor.document().text().len_utf16();
        let state = editor.lsp().borrow();
        let marks: Vec<(Range<usize>, Severity)> = state
            .marks
            .iter()
            .take_while(|m| m.range().start <= visible.end)
            .filter(|m| m.item.severity >= Severity::Info)
            .map(|m| (shown_range(&m.range(), length), m.item.severity))
            .filter(|(range, _)| range.end > visible.start && range.start < visible.end)
            .filter(|(range, _)| !editor.hidden_by_fold(range.start))
            .collect();
        drop(state);
        for (range, severity) in marks {
            let Some(text_range) = text_range(&content, &range) else {
                continue;
            };
            severity.color().setStroke();
            let block = RcBlock::new(
                |_: *mut NSTextRange, frame: NSRect, _: f64, _: NonNull<NSTextContainer>| -> Bool {
                    ide_ui_common::util::guarded(Bool::NO, || {
                        let frame = NSRect::new(
                            NSPoint::new(frame.origin.x + origin.x, frame.origin.y + origin.y),
                            frame.size,
                        );
                        if frame.origin.y <= dirty.origin.y + dirty.size.height
                            && frame.origin.y + frame.size.height >= dirty.origin.y
                        {
                            wave(&frame);
                        }
                        Bool::YES
                    })
                },
            );
            layout.enumerateTextSegmentsInRange_type_options_usingBlock(
                &text_range,
                NSTextLayoutManagerSegmentType::Standard,
                NSTextLayoutManagerSegmentOptions::RangeNotRequired,
                &block,
            );
        }
    }
}

/// A diagnostic's range as it is drawn: an empty one covers the character after it, or before it at the end.
fn shown_range(range: &Range<usize>, length: usize) -> Range<usize> {
    if !range.is_empty() {
        return range.clone();
    }
    if range.end < length {
        range.start..range.end + 1
    } else {
        range.start.saturating_sub(1)..range.end
    }
}

/// A wavy line along the bottom of `frame`.
fn wave(frame: &NSRect) {
    let path = NSBezierPath::bezierPath();
    let bottom = frame.origin.y + frame.size.height - 1.0;
    let end = frame.origin.x + frame.size.width.max(4.0);
    let mut x = frame.origin.x;
    path.moveToPoint(NSPoint::new(x, bottom));
    let mut up = true;
    while x < end {
        x += 2.0;
        path.lineToPoint(NSPoint::new(x, if up { bottom - 2.0 } else { bottom }));
        up = !up;
    }
    path.setLineWidth(1.1);
    path.stroke();
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod equivalence;

pub(crate) mod arriving;
pub(crate) mod blocks;

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
