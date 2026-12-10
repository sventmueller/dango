//! The monospaced text of the code screen: one selectable text view as wide as its longest line, over bands that tint
//! a diff's lines across the whole width.

use ide_companion::DiffKind;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadMarker};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSAttributedString, NSDictionary, NSMutableAttributedString, NSString};
use objc2_ui_kit::{
    NSAttributedStringNSExtendedStringDrawing, NSLineBreakMode, NSMutableParagraphStyle, NSStringDrawingOptions,
    UIColor, UIEdgeInsets, UIFont, UITextView, UIView,
};

use super::Body;
use crate::kit::Text;
use crate::look::ns;

/// Room around the text.
const PAD: f64 = 12.0;
/// How wide the text may grow; TextKit lays out within it, so it only must exceed every line.
const UNBOUNDED: f64 = 1.0e7;

/// The band behind a diff line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tint {
    Hunk,
    Added,
    Removed,
}

impl Tint {
    fn colour(self) -> Retained<UIColor> {
        match self {
            Tint::Hunk => UIColor::tertiarySystemFillColor(),
            Tint::Added => UIColor::systemGreenColor().colorWithAlphaComponent(0.18),
            Tint::Removed => UIColor::systemRedColor().colorWithAlphaComponent(0.18),
        }
    }
}

/// A line to draw: its text, its colour and the band behind it.
struct Line {
    text: String,
    colour: Retained<UIColor>,
    tint: Option<Tint>,
}

/// The view of `body` with `note` above it when `note_first`, else below, at least `min_width` wide; and its size.
pub(super) fn mono(
    mtm: MainThreadMarker,
    body: &Body,
    note: Option<&str>,
    note_first: bool,
    min_width: f64,
) -> (Retained<UIView>, CGSize) {
    let font = Text::Footnote.mono();
    // SAFETY: reading the line height of a font UIKit just made.
    let height = unsafe { font.lineHeight() }.ceil();
    // Every line gets the same height, so the bands behind them can be placed by their number.
    let style = NSMutableParagraphStyle::new();
    style.setLineBreakMode(NSLineBreakMode::ByClipping);
    style.setMinimumLineHeight(height);
    style.setMaximumLineHeight(height);
    let lines = lines(body);
    let text = NSMutableAttributedString::new();
    let note_piece = note.map(|n| piece(n, &Text::Footnote.font(), &UIColor::secondaryLabelColor(), &style));
    let gap = piece("\n\n", &font, &UIColor::labelColor(), &style);
    if note_first && let Some(note) = &note_piece {
        text.appendAttributedString(note);
        text.appendAttributedString(&gap);
    }
    // An empty text measures one line of the default font.
    let first = if text.length() == 0 { 0.0 } else { measure(&text).height };
    for (n, line) in lines.iter().enumerate() {
        if n > 0 {
            text.appendAttributedString(&piece("\n", &font, &UIColor::labelColor(), &style));
        }
        text.appendAttributedString(&piece(&line.text, &font, &line.colour, &style));
    }
    if !note_first && let Some(note) = &note_piece {
        text.appendAttributedString(&gap);
        text.appendAttributedString(note);
    }
    let bounds = measure(&text);
    let size = CGSize {
        width: (bounds.width.ceil() + 3.0 * PAD).max(min_width),
        height: bounds.height.ceil() + 2.0 * PAD,
    };
    let holder = UIView::new(mtm);
    for (from, count, tint) in bands(&lines) {
        let band = UIView::new(mtm);
        band.setBackgroundColor(Some(&tint.colour()));
        band.setFrame(CGRect {
            origin: CGPoint {
                x: 0.0,
                y: PAD + first + from as f64 * height,
            },
            size: CGSize {
                width: size.width,
                height: count as f64 * height,
            },
        });
        holder.addSubview(&band);
    }
    let view = view(mtm, &text, size);
    view.setFrame(CGRect {
        origin: CGPoint::ZERO,
        size,
    });
    holder.addSubview(&view);
    (holder, size)
}

/// The runs of lines with the same band: the first line's number, how many lines, and the band.
fn bands(lines: &[Line]) -> Vec<(usize, usize, Tint)> {
    let mut bands: Vec<(usize, usize, Tint)> = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        let Some(tint) = line.tint else { continue };
        match bands.last_mut() {
            Some((from, count, last)) if *last == tint && *from + *count == n => *count += 1,
            _ => bands.push((n, 1, tint)),
        }
    }
    bands
}

fn measure(text: &NSAttributedString) -> CGSize {
    text.boundingRectWithSize_options_context(
        CGSize {
            width: UNBOUNDED,
            height: UNBOUNDED,
        },
        NSStringDrawingOptions::UsesLineFragmentOrigin | NSStringDrawingOptions::UsesFontLeading,
        None,
    )
    .size
}

/// A text view that shows `text` unwrapped and lets the user select and copy it.
fn view(mtm: MainThreadMarker, text: &NSAttributedString, size: CGSize) -> Retained<UIView> {
    let view = UITextView::new(mtm);
    view.setEditable(false);
    view.setSelectable(true);
    view.setScrollEnabled(false);
    view.setBackgroundColor(Some(&UIColor::clearColor()));
    view.setTextContainerInset(UIEdgeInsets {
        top: PAD,
        left: PAD,
        bottom: PAD,
        right: PAD,
    });
    let container = view.textContainer();
    container.setLineFragmentPadding(0.0);
    container.setWidthTracksTextView(false);
    container.setSize(CGSize {
        width: size.width,
        height: UNBOUNDED,
    });
    view.setAttributedText(Some(text));
    view.into_super().into_super()
}

/// The lines of `body`, a diff's with the sign git gives them.
fn lines(body: &Body) -> Vec<Line> {
    let line = |text: String, colour: Retained<UIColor>, tint: Option<Tint>| Line {
        text: text.replace('\t', "    "),
        colour,
        tint,
    };
    match body {
        Body::Lines(lines) => lines
            .iter()
            .map(|l| line(l.clone(), UIColor::labelColor(), None))
            .collect(),
        Body::Markdown(text) => text
            .lines()
            .map(|l| line(l.to_owned(), UIColor::labelColor(), None))
            .collect(),
        Body::Diff(lines) => lines
            .iter()
            .map(|diff| {
                let text = &diff.text;
                match diff.kind {
                    DiffKind::Hunk => line(text.clone(), UIColor::secondaryLabelColor(), Some(Tint::Hunk)),
                    DiffKind::Context => line(format!(" {text}"), UIColor::labelColor(), None),
                    DiffKind::Added => line(format!("+{text}"), UIColor::labelColor(), Some(Tint::Added)),
                    DiffKind::Removed => line(format!("-{text}"), UIColor::labelColor(), Some(Tint::Removed)),
                }
            })
            .collect(),
    }
}

fn piece(text: &str, font: &UIFont, colour: &UIColor, style: &NSMutableParagraphStyle) -> Retained<NSAttributedString> {
    // SAFETY: the attribute names are immutable strings UIKit exports.
    let (f, c, p) = unsafe {
        (
            objc2_ui_kit::NSFontAttributeName,
            objc2_ui_kit::NSForegroundColorAttributeName,
            objc2_ui_kit::NSParagraphStyleAttributeName,
        )
    };
    let keys: [&NSString; 3] = [f, c, p];
    let values: [&AnyObject; 3] = [font.as_ref(), colour.as_ref(), style.as_ref()];
    let attributes = NSDictionary::from_slices(&keys, &values);
    // SAFETY: each attribute holds the type UIKit expects for its name: a font, a colour and a paragraph style.
    unsafe { NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &ns(text), Some(&attributes)) }
}
