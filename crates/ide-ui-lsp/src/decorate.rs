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

use super::ViewState;
use crate::editor::Editor;
use ide_ui_common::constant;
use ide_ui_common::text_view::text_range;

/// How serious a diagnostic is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[expect(missing_docs, reason = "the names say it")]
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

/// A stretch the server gave a colour of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Painted {
    /// The stretch, in UTF-16 offsets of the document.
    pub range: Range<usize>,
    /// The palette colour it shows in.
    pub token: Token,
}

/// The palette colour of a semantic token type; variables, parameters and what the lexer colours keep their look.
fn token_of(kind: &str) -> Option<Token> {
    Some(match kind {
        "type" | "class" | "struct" | "enum" | "interface" | "typeParameter" | "typeAlias" | "union" | "trait"
        | "builtinType" | "namespace" | "selfTypeKeyword" => Token::Url,
        "function" | "method" => Token::Math,
        "macro" | "decorator" | "attribute" | "derive" => Token::Html,
        "enumMember" | "constParameter" => Token::LinkText,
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
    let (removed, added) = (old.end - old.start, change.text_utf16);
    shift_marks(&mut state.marks, change);
    arriving::edited(&mut state.arriving, change);
    let moved = state.repaint.edited.take().map(|mut range| {
        follow(&mut range, change);
        range
    });
    let mut edited = union(moved, old.start..old.start + added);
    let tokens = &mut state.tokens;
    let first = tokens.partition_point(|p| p.range.end <= old.start);
    let behind = first + tokens[first..].partition_point(|p| p.range.start < old.end);
    for painted in tokens.drain(first..behind) {
        let mut range = painted.range;
        follow(&mut range, change);
        edited = union(Some(edited), range);
    }
    for painted in &mut tokens[first..] {
        painted.range = painted.range.start - removed + added..painted.range.end - removed + added;
    }
    state.repaint.edited = Some(edited);
    // An edit within one line leaves every diagnostic on its line, so their lines need not be found again.
    let within_line = change.start.line == change.old_end.line && change.start.line == change.new_end.line;
    state.line_marks = state
        .line_marks
        .take()
        .filter(|(seen, _)| within_line && seen.get() + 1 == change.revision.get())
        .map(|(_, lines)| (change.revision, lines));
}

/// Moves `marks`, ordered by start, with an edit.
fn shift_marks(marks: &mut [Mark], change: &Change) {
    let old = &change.utf16;
    let (removed, added) = (old.end - old.start, change.text_utf16);
    let behind = marks.partition_point(|m| m.range.start < old.end);
    for mark in &mut marks[..behind] {
        follow(&mut mark.range, change);
    }
    for mark in &mut marks[behind..] {
        // An empty mark where nothing was removed stays in front of what is typed there, as `follow` keeps it.
        if mark.range.end > old.start {
            mark.range = mark.range.start - removed + added..mark.range.end - removed + added;
        }
    }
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
    if same_marks(&view.lsp().borrow().marks, source, &marks) {
        return;
    }
    let old = std::mem::take(&mut view.lsp().borrow_mut().marks);
    let mut marks = replaced(old, source, marks);
    // The other servers' marks follow the new ones in order, which the stable sort merges in one pass.
    sort_marks(&mut marks);
    let alone = marks.iter().all(|m| m.source == source);
    let revision = view.document().revision();
    {
        let mut state = view.lsp().borrow_mut();
        state.marks = marks;
        state.line_marks = lines.filter(|_| alone).map(|lines| (revision, Rc::new(lines)));
    }
    paint(view);
    view.redraw_gutter();
    view.diagnostics_changed();
    super::status::refresh(view);
}

/// The stretches `tokens` colour in `text`, the text they were computed for; decoding the tokens of a long document
/// takes a while, so it runs off the main thread.
pub(crate) fn painted(text: &Text, tokens: &SemanticTokens) -> Vec<Painted> {
    let mut line_start = (u32::MAX, 0usize);
    tokens
        .tokens
        .iter()
        .filter_map(|token| {
            let kind = token_of(tokens.kind(token)?)?;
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
        let old = std::mem::replace(&mut state.tokens, painted);
        let changed = (old != state.tokens).then(|| changed_within(&old, &state.tokens, &visible));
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

/// The marks of `old` from other servers than `source` with `new`, the marks `source` sends now (E140).
/// Whether the marks of `source` among `old` are `new`, in the same order.
fn same_marks(old: &[Mark], source: u64, new: &[Mark]) -> bool {
    let mut kept = old.iter().filter(|m| m.source == source);
    new.iter().all(|mark| kept.next() == Some(mark)) && kept.next().is_none()
}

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
    for mark in state.marks.iter().filter(|m| m.severity >= Severity::Info) {
        let Ok(byte) = text.utf16_to_byte(mark.range.start.min(text.len_utf16())) else {
            continue;
        };
        let entry = lines
            .entry(text.line_of(byte))
            .or_insert_with(|| (mark.range.start, Vec::new()));
        if entry.1.first().is_none_or(|(top, _)| mark.severity > *top) {
            entry.0 = mark.range.start;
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
    lines_of_marks(view.document().text(), &state.marks)
}

/// `marks`, ordered by `sort_marks`, by the line of `text` they start on.
fn lines_of_marks(text: &Text, marks: &[Mark]) -> LineMarks {
    let mut lines = LineMarks::new();
    for mark in marks.iter().filter(|m| m.severity >= Severity::Info) {
        let Ok(byte) = text.utf16_to_byte(mark.range.start.min(text.len_utf16())) else {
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
        return;
    };
    let foreground = constant!(NSForegroundColorAttributeName);
    for painted in overlapping(&state.tokens, range) {
        if let Some(range) = text_range(&content, &painted.range) {
            let color: Retained<AnyObject> = crate::host::palette_color(painted.token).into();
            // SAFETY: The value of the foreground colour attribute is a colour.
            unsafe { layout.addRenderingAttribute_value_forTextRange(foreground, Some(&color), &range) };
        }
    }
}

fn finish_paint(view: &dyn Editor) {
    view.paint_found();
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
        let reaching = state.marks.partition_point(|m| m.range.start <= visible.end);
        let marks: Vec<(Range<usize>, Severity)> = state.marks[..reaching]
            .iter()
            .filter(|m| m.severity >= Severity::Info)
            .map(|m| (shown_range(&m.range, length), m.severity))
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
mod tests {
    use ide_document::{Document, Edit};

    use super::*;

    fn change(text: &str, range: Range<usize>, new: &str) -> Change {
        let mut document = Document::untitled(text);
        document
            .apply(Edit {
                range_utf16: range,
                text: new.into(),
            })
            .unwrap()
    }

    fn mark(source: u64, message: &str) -> Mark {
        Mark {
            range: 0..1,
            severity: Severity::Error,
            message: message.into(),
            diagnostic: Diagnostic::default(),
            source,
        }
    }

    #[test]
    fn each_server_replaces_only_its_own_diagnostics() {
        let both = replaced(vec![mark(1, "main old")], 2, vec![mark(2, "eslint")]);
        let after = replaced(both, 1, vec![mark(1, "main new")]);
        let mut messages: Vec<_> = after.iter().map(|m| m.message.as_str()).collect();
        messages.sort_unstable();
        assert_eq!(messages, ["eslint", "main new"]);
        let cleared = replaced(after, 2, Vec::new());
        assert_eq!(cleared.len(), 1);
    }

    #[test]
    fn a_server_sending_its_marks_again_changes_nothing_while_another_or_a_new_one_does() {
        let old = vec![mark(1, "a"), mark(2, "other"), mark(1, "b")];
        assert!(same_marks(&old, 1, &[mark(1, "a"), mark(1, "b")]));
        assert!(same_marks(&old, 3, &[]));
        assert!(!same_marks(&old, 1, &[mark(1, "a")]));
        assert!(!same_marks(&old, 1, &[mark(1, "a"), mark(1, "b"), mark(1, "c")]));
        assert!(!same_marks(&old, 2, &[mark(2, "changed")]));
    }

    #[test]
    fn ranges_follow_edits_before_and_after_them_and_note_edits_inside() {
        let text = "0123456789";
        let mut after = 5..7;
        assert!(follow(&mut after, &change(text, 1..2, "abc")));
        assert_eq!(after, 7..9);
        let mut before = 1..3;
        assert!(
            follow(&mut before, &change(text, 3..3, "x")),
            "typing right after a range leaves it"
        );
        assert_eq!(before, 1..3);
        let mut inside = 2..6;
        assert!(!follow(&mut inside, &change(text, 3..4, "")));
        assert_eq!(inside, 2..5);
        let mut covered = 4..5;
        assert!(!follow(&mut covered, &change(text, 2..8, "zz")));
        assert_eq!(covered, 2..4);
    }

    fn painted(range: Range<usize>) -> Painted {
        Painted {
            range,
            token: Token::Url,
        }
    }

    #[test]
    fn the_tokens_of_a_stretch_are_found_by_place() {
        let tokens: Vec<Painted> = [0..2, 4..6, 8..12, 14..15].into_iter().map(painted).collect();
        let found = |range: Range<usize>| -> Vec<Range<usize>> {
            overlapping(&tokens, &range).iter().map(|p| p.range.clone()).collect()
        };
        assert_eq!(found(5..9), [4..6, 8..12]);
        assert_eq!(found(6..8), Vec::<Range<usize>>::new());
        assert_eq!(found(10..20), [8..12, 14..15]);
        assert_eq!(found(0..1), [painted(0..2).range]);
        assert_eq!(found(15..30), Vec::<Range<usize>>::new());
    }

    #[test]
    fn an_edit_marks_its_text_and_the_tokens_it_took_for_painting_again() {
        let mut state = ViewState {
            tokens: [0..2, 4..6, 8..10].into_iter().map(painted).collect(),
            ..ViewState::default()
        };
        shift(&mut state, &change("0123456789", 5..5, "ab"));
        let kept: Vec<Range<usize>> = state.tokens.iter().map(|p| p.range.clone()).collect();
        assert_eq!(kept, [0..2, 10..12]);
        assert_eq!(
            state.repaint.edited,
            Some(4..8),
            "the inserted text and the token it split"
        );
        shift(&mut state, &change("01234ab56789", 0..1, ""));
        assert_eq!(
            state.repaint.edited,
            Some(0..7),
            "the earlier stretch moves with the text"
        );
    }

    #[test]
    fn shifting_by_place_moves_marks_and_tokens_as_following_each_one_does() {
        let text = "0123456789012345678901234567890123456789";
        let tokens = [0..2, 3..3, 4..6, 8..12, 14..15, 20..26, 30..31];
        let marks = [0..4, 2..3, 5..5, 5..9, 10..30, 12..13, 20..20, 33..39];
        for start in 0..text.len() {
            for end in start..(start + 6).min(text.len()) {
                for new in ["", "x", "abc"] {
                    let edit = change(text, start..end, new);
                    let mut state = ViewState {
                        tokens: tokens.iter().cloned().map(painted).collect(),
                        marks: marks
                            .iter()
                            .map(|range| Mark {
                                range: range.clone(),
                                ..mark(1, "")
                            })
                            .collect(),
                        ..ViewState::default()
                    };
                    shift(&mut state, &edit);
                    let mut expected_tokens = tokens.to_vec();
                    expected_tokens.retain_mut(|range| follow(range, &edit));
                    let mut expected_marks = marks.to_vec();
                    for range in &mut expected_marks {
                        follow(range, &edit);
                    }
                    let got_tokens: Vec<_> = state.tokens.iter().map(|p| p.range.clone()).collect();
                    let got_marks: Vec<_> = state.marks.iter().map(|m| m.range.clone()).collect();
                    assert_eq!(got_tokens, expected_tokens, "tokens after {start}..{end} → {new:?}");
                    assert_eq!(got_marks, expected_marks, "marks after {start}..{end} → {new:?}");
                }
            }
        }
    }

    #[test]
    fn the_lines_of_the_diagnostics_outlast_an_edit_within_a_line_but_not_a_new_line() {
        let found = || Some((ide_document::Revision::FIRST, Rc::new(LineMarks::new())));
        let mut state = ViewState {
            line_marks: found(),
            ..ViewState::default()
        };
        let typed = change("ab\ncd\n", 1..1, "x");
        shift(&mut state, &typed);
        assert_eq!(state.line_marks.as_ref().map(|(seen, _)| *seen), Some(typed.revision));
        state.line_marks = found();
        shift(&mut state, &change("ab\ncd\n", 1..1, "\n"));
        assert!(state.line_marks.is_none());
    }

    #[test]
    fn new_tokens_repaint_only_the_stretch_on_screen_whose_colours_changed() {
        let old: Vec<Painted> = [0..2, 4..6, 8..10, 12..14, 30..32].into_iter().map(painted).collect();
        assert_eq!(changed_within(&old, &old, &(0..20)), None);
        let mut new = old.clone();
        new[2].token = Token::Math;
        assert_eq!(changed_within(&old, &new, &(0..20)), Some(8..10));
        new.insert(3, painted(11..12));
        assert_eq!(changed_within(&old, &new, &(0..20)), Some(8..12));
        assert_eq!(changed_within(&old, &new, &(0..9)), Some(8..9), "cut to the screen");
        new[5].range = 30..33;
        assert_eq!(changed_within(&old, &new, &(0..20)), Some(8..12), "off screen");
        assert_eq!(changed_within(&old, &[], &(0..20)), Some(0..14));
    }

    #[test]
    fn token_types_map_to_the_palette_where_the_lexer_cannot_tell() {
        assert_eq!(token_of("struct"), Some(Token::Url));
        assert_eq!(token_of("function"), Some(Token::Math));
        assert_eq!(token_of("variable"), None);
        assert_eq!(token_of("keyword"), None);
    }
}

pub(crate) mod arriving;

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
