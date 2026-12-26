//! The cells of a diff's lines: the numbers, the marker and the text, for the unified view and for either side of the
//! one in two columns.

use ide_git::{Line, LineKind};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadOnly};
use objc2_app_kit::{
    NSBackgroundColorAttributeName, NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName,
    NSLineBreakMode, NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSStringDrawing, NSTableColumn,
    NSTableView, NSTextAlignment, NSTextField, NSUserInterfaceItemIdentification, NSView, NSWorkspace,
};
use objc2_foundation::{NSDictionary, NSMutableAttributedString, NSRange, NSRect, NSString};
use splat_i18n::{t, tf};

use super::model::{Room, Side};
use super::shown::{shown_chars, shown_map, shown_ranges};
use crate::inline::{Mark, Moved};
use ide_ui_common::constant;
use ide_ui_common::paint;
use ide_ui_common::util::{label, ns, set_label};

/// The space above and below a line together.
const LINE_PAD: f64 = 3.0;
/// The room a label leaves beside its text.
const TEXT_INSETS: f64 = 5.0;
/// How tall a line with characters of another font is, as a multiple of the text size.
const FOREIGN_LINE: f64 = 1.6;

/// What a column shows of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    Number(Side),
    Mark,
    Text,
}

/// The columns of the unified view by their identifier.
pub(crate) const ONE: [(&str, Part); 4] = [
    ("old", Part::Number(Side::Old)),
    ("new", Part::Number(Side::New)),
    ("mark", Part::Mark),
    ("text", Part::Text),
];

/// The columns of the view in two columns by their identifier, each with its side.
pub(crate) const TWO: [(&str, Side, Part); 6] = [
    ("old.number", Side::Old, Part::Number(Side::Old)),
    ("old.mark", Side::Old, Part::Mark),
    ("old.text", Side::Old, Part::Text),
    ("new.number", Side::New, Part::Number(Side::New)),
    ("new.mark", Side::New, Part::Mark),
    ("new.text", Side::New, Part::Text),
];

/// The identifier of the cells of a side without a line.
const EMPTY: &str = "empty";

/// The background of an added or removed line, or of a moved one; the marker column says the same in a sign.
pub(crate) fn background(kind: LineKind, moved: bool) -> Option<Retained<NSColor>> {
    let strong = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast();
    let alpha = if strong { 0.32 } else { 0.16 };
    match kind {
        LineKind::Context => None,
        _ if moved => Some(paint::blue().colorWithAlphaComponent(alpha)),
        LineKind::Added => Some(paint::green().colorWithAlphaComponent(alpha)),
        LineKind::Removed => Some(paint::red().colorWithAlphaComponent(alpha)),
    }
}

/// The ground of the changed words of an added or removed line, over the line's own.
fn word_background(kind: LineKind) -> Retained<NSColor> {
    let strong = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast();
    let alpha = if strong { 0.5 } else { 0.3 };
    match kind {
        LineKind::Added => paint::green(),
        _ => paint::red(),
    }
    .colorWithAlphaComponent(alpha)
}

/// The marker of a moved line, in place of `+` or `−`.
const MOVED_MARKER: &str = "⇅";

pub(crate) fn marker(kind: LineKind) -> &'static str {
    match kind {
        LineKind::Added => "+",
        LineKind::Removed => "−",
        LineKind::Context => " ",
    }
}

/// The fonts and the cells of a diff's lines, as the diff tab and the review show them.
pub(crate) struct LineCells {
    size: f64,
    font: Retained<NSFont>,
    number_font: Retained<NSFont>,
    /// The width of a narrow character.
    advance: f64,
    /// How much taller a text is for each line more.
    leading: f64,
}

impl LineCells {
    /// The cells for lines set in `size` points.
    pub(crate) fn new(size: f64) -> LineCells {
        let regular = constant!(objc2_app_kit::NSFontWeightRegular);
        let font = NSFont::monospacedSystemFontOfSize_weight(size, regular);
        let attributes = NSDictionary::<NSString, AnyObject>::from_retained_objects(
            &[constant!(NSFontAttributeName)],
            &[font.clone().into()],
        );
        // SAFETY: The attributes hold a font, as the method expects.
        let measured = |text: &str| unsafe { ns(text).sizeWithAttributes(Some(&attributes)) };
        let ten = measured("0000000000");
        LineCells {
            size,
            number_font: NSFont::monospacedDigitSystemFontOfSize_weight((size - 1.0).max(9.0), regular),
            advance: ten.width / 10.0,
            leading: (measured("0\n0").height - ten.height).ceil(),
            font,
        }
    }

    /// How much larger than at the default size of a diff's text it is.
    pub(crate) fn share(&self) -> f64 {
        self.size / ide_core::settings::keys::FONT_SIZE.default_value()
    }

    pub(crate) fn line_height(&self) -> f64 {
        (self.font.ascender() - self.font.descender() + self.font.leading()).ceil() + LINE_PAD
    }

    /// How many narrow characters fit on a line of a text column `width` wide.
    pub(crate) fn per_line(&self, width: f64) -> usize {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the characters of a line on screen, at least one"
        )]
        let fitting = ((width - TEXT_INSETS) / self.advance).max(1.0) as usize;
        fitting
    }

    /// How tall the row of texts that take `room` is where `per_line` narrow characters fit on a line.
    pub(crate) fn wrapped_height(&self, room: Room, per_line: usize) -> f64 {
        let lines = room.lines(per_line);
        if lines == 1 {
            return self.line_height();
        }
        let foreign = (self.size * FOREIGN_LINE).ceil();
        let leading = if room.is_foreign() {
            self.leading.max(foreign)
        } else {
            self.leading
        };
        self.line_height() + (lines - 1) as f64 * leading
    }

    /// Makes `column` as wide as the longest of `lines`, so long lines scroll sideways instead of being cut.
    pub(crate) fn fit<'a>(&self, column: &NSTableColumn, lines: impl Iterator<Item = &'a Line>) {
        let longest = lines.map(shown_chars).max().unwrap_or(0);
        let chars = u32::try_from(longest).unwrap_or(u32::MAX);
        let width = f64::from(chars) * self.font.maximumAdvancement().width + 24.0;
        column.setMinWidth(width.max(200.0));
        if column.width() < width {
            column.setWidth(width);
        }
    }

    /// The cell of `column` of the unified view for `line` with its marks, reusing one the table keeps.
    pub(crate) fn cell(
        &self,
        table: &NSTableView,
        column: &str,
        line: &Line,
        mark: Option<&Mark>,
    ) -> Option<Retained<NSView>> {
        let (id, part) = ONE.into_iter().find(|(id, _)| *id == column)?;
        let field = kept(table, id, false);
        self.fill(&field, part, line, mark, false);
        Some(field.into_super().into_super())
    }

    /// The cell of `column` of the view in two columns, for the line with its marks that `line` finds on the column's
    /// side, reusing one the table keeps; VoiceOver names the side with the number and the text.
    pub(crate) fn side_cell<'a>(
        &self,
        table: &NSTableView,
        column: &str,
        line: impl Fn(Side) -> Option<(&'a Line, Option<&'a Mark>)>,
    ) -> Option<Retained<NSView>> {
        let (id, side, part) = TWO.into_iter().find(|(id, ..)| *id == column)?;
        let Some((line, mark)) = line(side) else {
            return Some(empty(table));
        };
        let field = kept(table, id, part == Part::Text);
        self.fill(&field, part, line, mark, true);
        let spoken = match (part, side) {
            (Part::Number(side), _) => number(line, side).map(|number| match side {
                Side::Old => tf("Alte Zeile {}", &[&number]),
                Side::New => tf("Neue Zeile {}", &[&number]),
            }),
            (Part::Text, Side::Old) => Some(tf("Alt: {}", &[&line.text()])),
            (Part::Text, Side::New) => Some(tf("Neu: {}", &[&line.text()])),
            (Part::Mark, _) => return Some(field.into_super().into_super()),
        };
        set_label(&field, spoken.as_deref());
        Some(field.into_super().into_super())
    }

    fn fill(&self, field: &NSTextField, part: Part, line: &Line, mark: Option<&Mark>, wraps: bool) {
        let moved = mark.and_then(|mark| mark.moved).map(Moved::describe);
        match part {
            Part::Number(side) => {
                field.setFont(Some(&self.number_font));
                field.setTextColor(Some(&paint::text_muted()));
                field.setAlignment(NSTextAlignment::Right);
                field.setStringValue(&ns(&number(line, side).unwrap_or_default()));
                set_label(field, None);
            }
            Part::Mark => self.fill_marker(field, line.kind, moved.as_deref()),
            Part::Text => self.fill_text(field, line, mark, wraps),
        }
        field.setToolTip(moved.as_deref().map(ns).as_deref());
    }

    /// The marker column: `+`, `−` or, for a line of a moved block, a sign of its own that names the other place.
    fn fill_marker(&self, field: &NSTextField, kind: LineKind, moved: Option<&str>) {
        field.setFont(Some(&self.font));
        field.setAlignment(NSTextAlignment::Center);
        let color = match kind {
            LineKind::Context => paint::text_muted(),
            _ if moved.is_some() => paint::blue(),
            LineKind::Added => paint::green(),
            LineKind::Removed => paint::red(),
        };
        field.setTextColor(Some(&color));
        let sign = if moved.is_some() { MOVED_MARKER } else { marker(kind) };
        field.setStringValue(&ns(sign));
        let spoken = match kind {
            LineKind::Added => t("hinzugefügt"),
            LineKind::Removed => t("entfernt"),
            LineKind::Context => t("unverändert"),
        };
        let spoken = moved.map_or_else(|| spoken.to_string(), |moved| format!("{spoken}, {moved}"));
        set_label(field, Some(&spoken));
    }

    /// The text column, with the changed words on a stronger ground of the line's colour.
    fn fill_text(&self, field: &NSTextField, line: &Line, mark: Option<&Mark>, wraps: bool) {
        field.setFont(Some(&self.font));
        field.setTextColor(Some(&paint::text()));
        field.setAlignment(NSTextAlignment::Left);
        let (text, map) = shown_map(&line.text());
        let ranges = mark.map_or_else(Vec::new, |mark| shown_ranges(&map, &mark.changed));
        if ranges.is_empty() {
            field.setStringValue(&ns(&text));
        } else {
            let styled = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(&text));
            let whole = NSRange::new(0, text.encode_utf16().count());
            let ground = word_background(line.kind);
            let set = |key: &NSString, value: &AnyObject, range: NSRange| {
                // SAFETY: Each key is AppKit's attribute key for a value of the type passed with it.
                unsafe { styled.addAttribute_value_range(key, value, range) };
            };
            set(constant!(NSFontAttributeName), &self.font, whole);
            set(constant!(NSForegroundColorAttributeName), &paint::text(), whole);
            if wraps {
                // The breaking of the field's cell does not reach a styled text, which would wrap at words.
                let style = NSMutableParagraphStyle::new();
                style.setLineBreakMode(NSLineBreakMode::ByCharWrapping);
                set(constant!(NSParagraphStyleAttributeName), &style, whole);
            }
            for range in ranges {
                set(constant!(NSBackgroundColorAttributeName), &ground, range);
            }
            field.setAttributedStringValue(&styled);
        }
        set_label(field, None);
    }
}

/// The number of `line` on `side`, where it has one.
fn number(line: &Line, side: Side) -> Option<String> {
    match side {
        Side::Old => line.old_number,
        Side::New => line.new_number,
    }
    .map(|number| number.to_string())
}

/// A label of the column `id` that `table` keeps for reuse, else a new one, which wraps at any character or cuts its
/// text off.
fn kept(table: &NSTableView, id: &str, wraps: bool) -> Retained<NSTextField> {
    // SAFETY: The identifier names cells this function made, which are plain labels; no owner is involved.
    let kept = unsafe { table.makeViewWithIdentifier_owner(&ns(id), None) };
    kept.and_then(|view| view.downcast::<NSTextField>().ok())
        .unwrap_or_else(|| {
            let field = if wraps {
                NSTextField::wrappingLabelWithString(&ns(""), table.mtm())
            } else {
                label(table.mtm(), "")
            };
            field.setSelectable(false);
            field.setIdentifier(Some(&ns(id)));
            field.setLineBreakMode(if wraps {
                NSLineBreakMode::ByCharWrapping
            } else {
                NSLineBreakMode::ByClipping
            });
            field
        })
}

/// The cell of a side without a line, of which VoiceOver says nothing.
fn empty(table: &NSTableView) -> Retained<NSView> {
    // SAFETY: The identifier names views this function made; no owner is involved.
    let kept = unsafe { table.makeViewWithIdentifier_owner(&ns(EMPTY), None) };
    kept.unwrap_or_else(|| {
        let view = NSView::initWithFrame(NSView::alloc(table.mtm()), NSRect::ZERO);
        view.setIdentifier(Some(&ns(EMPTY)));
        view
    })
}
