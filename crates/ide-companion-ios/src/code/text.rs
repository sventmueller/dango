//! The monospaced text of the code screen: one selectable text view as wide as its longest line, over bands that tint
//! a diff's lines across the whole width. The text is set and measured off the main thread, the views made on it.

use std::cell::RefCell;

use ide_companion::DiffKind;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadMarker};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSAttributedString, NSDictionary, NSMutableAttributedString, NSRange, NSString};
use objc2_ui_kit::{
    NSAttributedStringNSExtendedStringDrawing, NSLineBreakMode, NSMutableParagraphStyle, NSStringDrawingOptions,
    UIColor, UIEdgeInsets, UIFont, UITextView, UIView,
};

use super::Body;
use crate::appearance::ns;
use crate::view_kit::Text;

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

/// A line to set: its text, whether it is dimmed, and the band behind it.
struct Line {
    text: String,
    dim: bool,
    tint: Option<Tint>,
}

/// What to set, with the fonts and colours made on the main thread.
pub(super) struct Job {
    pub(super) body: Body,
    pub(super) note: Option<&'static str>,
    /// The note goes above the text instead of below.
    pub(super) note_first: bool,
    mono: Retained<UIFont>,
    footnote: Retained<UIFont>,
    label: Retained<UIColor>,
    secondary: Retained<UIColor>,
}

impl Job {
    pub(super) fn new(body: Body, note: Option<&'static str>, note_first: bool) -> Self {
        Job {
            body,
            note,
            note_first,
            mono: Text::Footnote.mono(),
            footnote: Text::Footnote.font(),
            label: UIColor::labelColor(),
            secondary: UIColor::secondaryLabelColor(),
        }
    }
}

/// A text set and measured, ready for [`Mono::set`].
pub(super) struct Built {
    text: Retained<NSAttributedString>,
    /// The size the text takes, without room around it.
    bounds: CGSize,
    /// How far down the first line of the body starts, below a note above it.
    first: f64,
    /// The height of every line.
    line: f64,
    bands: Vec<(usize, usize, Tint)>,
}

// SAFETY: the attributed string is immutable once built and only read after crossing to the main thread; Apple
// documents attributed strings as safe to create and use from any thread.
unsafe impl Send for Built {}

/// Sets `job`'s text in one attributed string, colouring only the ranges that differ, and measures it; runs on any
/// thread.
pub(super) fn build(job: &Job) -> Built {
    // SAFETY: reading the line height of a font UIKit made.
    let line = unsafe { job.mono.lineHeight() }.ceil();
    // Every line gets the same height, so the bands behind them can be placed by their number.
    let style = NSMutableParagraphStyle::new();
    style.setLineBreakMode(NSLineBreakMode::ByClipping);
    style.setMinimumLineHeight(line);
    style.setMaximumLineHeight(line);
    let lines = lines(&job.body);
    let mut whole = Utf16Text::default();
    let mut note_range = None;
    if job.note_first
        && let Some(note) = job.note
    {
        note_range = Some(whole.push(note));
        whole.push("\n\n");
    }
    let body_from = whole.at;
    let mut dimmed = Vec::new();
    for (n, l) in lines.iter().enumerate() {
        if n > 0 {
            whole.push("\n");
        }
        let range = whole.push(&l.text);
        if l.dim {
            dimmed.push(range);
        }
    }
    if !job.note_first
        && let Some(note) = job.note
    {
        whole.push("\n\n");
        note_range = Some(whole.push(note));
    }
    let text = attributed(&whole.text, &job.mono, &job.label, &style);
    // SAFETY: the attribute names are immutable strings UIKit exports.
    let (font_key, colour_key) = unsafe {
        (
            objc2_ui_kit::NSFontAttributeName,
            objc2_ui_kit::NSForegroundColorAttributeName,
        )
    };
    for range in dimmed {
        // SAFETY: the foreground colour attribute holds a colour, and the range lies within the text.
        unsafe { text.addAttribute_value_range(colour_key, job.secondary.as_ref(), range) };
    }
    if let Some(range) = note_range {
        // SAFETY: the font attribute holds a font and the colour one a colour; the range lies within the text.
        unsafe {
            text.addAttribute_value_range(font_key, job.footnote.as_ref(), range);
            text.addAttribute_value_range(colour_key, job.secondary.as_ref(), range);
        }
    }
    // An empty text measures one line of the default font.
    let first = if body_from == 0 {
        0.0
    } else {
        measure(&text.attributedSubstringFromRange(NSRange::new(0, body_from))).height
    };
    let bounds = measure(&text);
    Built {
        text: Retained::into_super(text),
        bounds,
        first,
        line,
        bands: bands(&lines),
    }
}

/// A text with its length counted in UTF-16 units, as Foundation's ranges count.
#[derive(Default)]
struct Utf16Text {
    text: String,
    at: usize,
}

impl Utf16Text {
    /// Appends `piece`, giving its range.
    fn push(&mut self, piece: &str) -> NSRange {
        let length = piece.encode_utf16().count();
        let range = NSRange::new(self.at, length);
        self.text.push_str(piece);
        self.at += length;
        range
    }
}

/// The text view of the code screen and the bands behind it, kept while new texts arrive.
pub(super) struct Mono {
    pub(super) holder: Retained<UIView>,
    text: Retained<UITextView>,
    bands: RefCell<Vec<Retained<UIView>>>,
}

impl Mono {
    pub(super) fn new(mtm: MainThreadMarker) -> Self {
        let holder = UIView::new(mtm);
        let text = UITextView::new(mtm);
        text.setEditable(false);
        text.setSelectable(true);
        text.setScrollEnabled(false);
        text.setBackgroundColor(Some(&UIColor::clearColor()));
        text.setTextContainerInset(UIEdgeInsets {
            top: PAD,
            left: PAD,
            bottom: PAD,
            right: PAD,
        });
        let container = text.textContainer();
        container.setLineFragmentPadding(0.0);
        container.setWidthTracksTextView(false);
        holder.addSubview(&text);
        Mono {
            holder,
            text,
            bands: RefCell::new(Vec::new()),
        }
    }

    /// Shows `built`, at least `min_width` wide, keeping a selection that still fits; gives the size it takes.
    pub(super) fn set(&self, mtm: MainThreadMarker, built: &Built, min_width: f64) -> CGSize {
        let size = CGSize {
            width: (built.bounds.width.ceil() + 3.0 * PAD).max(min_width),
            height: built.bounds.height.ceil() + 2.0 * PAD,
        };
        for band in self.bands.borrow_mut().drain(..) {
            band.removeFromSuperview();
        }
        for &(from, count, tint) in &built.bands {
            let band = UIView::new(mtm);
            band.setBackgroundColor(Some(&tint.colour()));
            band.setFrame(CGRect {
                origin: CGPoint {
                    x: 0.0,
                    y: PAD + built.first + from as f64 * built.line,
                },
                size: CGSize {
                    width: size.width,
                    height: count as f64 * built.line,
                },
            });
            self.holder.insertSubview_belowSubview(&band, &self.text);
            self.bands.borrow_mut().push(band);
        }
        self.text.textContainer().setSize(CGSize {
            width: size.width,
            height: UNBOUNDED,
        });
        let selected = self.text.selectedRanges();
        self.text.setAttributedText(Some(&built.text));
        let length = built.text.length();
        let fits = |range: NSRange| range.length > 0 && range.end() <= length;
        if !selected.is_empty() && selected.iter().all(|value| value.get_range().is_some_and(fits)) {
            self.text.setSelectedRanges(&selected);
        }
        let frame = CGRect {
            origin: CGPoint::ZERO,
            size,
        };
        self.text.setFrame(frame);
        self.holder.setFrame(frame);
        size
    }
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

/// The lines of `body`, a diff's with the sign git gives them.
fn lines(body: &Body) -> Vec<Line> {
    let line = |text: String, dim: bool, tint: Option<Tint>| Line {
        text: text.replace('\t', "    "),
        dim,
        tint,
    };
    match body {
        Body::Lines(lines) => lines.iter().map(|l| line(l.clone(), false, None)).collect(),
        Body::Markdown(text) => text.lines().map(|l| line(l.to_owned(), false, None)).collect(),
        Body::Diff(lines) => lines
            .iter()
            .map(|diff| {
                let text = &diff.text;
                match diff.kind {
                    DiffKind::Hunk => line(text.clone(), true, Some(Tint::Hunk)),
                    DiffKind::Context => line(format!(" {text}"), false, None),
                    DiffKind::Added => line(format!("+{text}"), false, Some(Tint::Added)),
                    DiffKind::Removed => line(format!("-{text}"), false, Some(Tint::Removed)),
                }
            })
            .collect(),
    }
}

/// `text` in `font` and `colour` with paragraph style `style` throughout, as one attributed string.
fn attributed(
    text: &str,
    font: &UIFont,
    colour: &UIColor,
    style: &NSMutableParagraphStyle,
) -> Retained<NSMutableAttributedString> {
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
    unsafe {
        NSMutableAttributedString::initWithString_attributes(
            NSMutableAttributedString::alloc(),
            &ns(text),
            Some(&attributes),
        )
    }
}
