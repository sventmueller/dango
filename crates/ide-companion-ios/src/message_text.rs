//! An agent's message drawn from its markdown: text runs as attributed labels, code blocks in monospaced boxes.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadMarker};
use objc2_foundation::{NSAttributedString, NSDictionary, NSMutableAttributedString, NSString};
use objc2_ui_kit::{
    NSMutableParagraphStyle, UIColor, UIEdgeInsets, UIFont, UIFontDescriptorSymbolicTraits, UILayoutConstraintAxis,
    UIStackView, UIStackViewAlignment, UITextView, UIView,
};

use crate::appearance::ns;
use crate::markdown::{Block, Span, Style, blocks};
use crate::view_kit::{Text, activate, round, stack};

/// Room between paragraphs, and between list items.
const PARAGRAPH: f64 = 10.0;
const ITEM: f64 = 4.0;

/// The view of message `text` in style `base`, in `colour`.
pub(crate) fn message(mtm: MainThreadMarker, text: &str, base: Text, colour: &UIColor) -> Retained<UIStackView> {
    let column = stack(
        mtm,
        &[],
        UILayoutConstraintAxis::Vertical,
        PARAGRAPH,
        UIStackViewAlignment::Fill,
    );
    let run = NSMutableAttributedString::new();
    for block in blocks(text) {
        match block {
            Block::Code(code) => {
                flush(mtm, &column, &run);
                column.addArrangedSubview(&code_box(mtm, &code));
            }
            Block::Paragraph(spans) => append(&run, &spans, base, colour, &paragraph(0.0, PARAGRAPH)),
            Block::Heading(spans) => append(&run, &spans, Text::Headline, colour, &paragraph(0.0, ITEM)),
            Block::Item { marker, depth, spans } => {
                let indent = 16.0 * depth as f64;
                let style = paragraph(indent, ITEM);
                style.setHeadIndent(indent + if marker == "•" { 14.0 } else { 22.0 });
                let mut all = vec![Span {
                    text: format!("{marker} "),
                    style: Style::Plain,
                }];
                all.extend(spans);
                append(&run, &all, base, colour, &style);
            }
        }
    }
    flush(mtm, &column, &run);
    column
}

/// The attributed text of `spans` in style `base`.
pub(crate) fn inline(spans: &[Span], base: Text, colour: &UIColor) -> Retained<NSMutableAttributedString> {
    let run = NSMutableAttributedString::new();
    append(&run, spans, base, colour, &paragraph(0.0, 0.0));
    run
}

fn paragraph(indent: f64, after: f64) -> Retained<NSMutableParagraphStyle> {
    let style = NSMutableParagraphStyle::new();
    style.setFirstLineHeadIndent(indent);
    style.setHeadIndent(indent);
    style.setParagraphSpacing(after);
    style
}

/// Adds `spans` to `run` as a paragraph of their own.
fn append(
    run: &NSMutableAttributedString,
    spans: &[Span],
    base: Text,
    colour: &UIColor,
    style: &NSMutableParagraphStyle,
) {
    if run.length() > 0 {
        run.appendAttributedString(&piece("\n", &base.font(), colour, None, style));
    }
    let code = UIColor::tertiarySystemFillColor();
    for span in spans {
        let (font, background) = match span.style {
            Style::Plain => (base.font(), None),
            Style::Bold => (base.with(UIFontDescriptorSymbolicTraits::TraitBold), None),
            Style::Italic => (base.with(UIFontDescriptorSymbolicTraits::TraitItalic), None),
            Style::Code => (base.mono(), Some(&*code)),
        };
        run.appendAttributedString(&piece(&span.text, &font, colour, background, style));
    }
}

fn piece(
    text: &str,
    font: &UIFont,
    colour: &UIColor,
    background: Option<&UIColor>,
    style: &NSMutableParagraphStyle,
) -> Retained<NSAttributedString> {
    // SAFETY: the attribute names are immutable strings UIKit exports.
    let (f, c, b, p) = unsafe {
        (
            objc2_ui_kit::NSFontAttributeName,
            objc2_ui_kit::NSForegroundColorAttributeName,
            objc2_ui_kit::NSBackgroundColorAttributeName,
            objc2_ui_kit::NSParagraphStyleAttributeName,
        )
    };
    let mut keys: Vec<&NSString> = vec![f, c, p];
    let mut values: Vec<&AnyObject> = vec![font.as_ref(), colour.as_ref(), style.as_ref()];
    if let Some(background) = background {
        keys.push(b);
        values.push(background.as_ref());
    }
    let attributes = NSDictionary::from_slices(&keys, &values);
    // SAFETY: each attribute holds the type UIKit expects for its name: a font, colours and a paragraph style.
    unsafe { NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &ns(text), Some(&attributes)) }
}

/// Puts the text gathered in `run` into `column` and empties it.
fn flush(mtm: MainThreadMarker, column: &UIStackView, run: &NSMutableAttributedString) {
    if run.length() == 0 {
        return;
    }
    let view = selectable(
        mtm,
        &NSAttributedString::initWithAttributedString(NSAttributedString::alloc(), run),
    );
    column.addArrangedSubview(&view);
    run.setAttributedString(&NSAttributedString::new());
}

/// `text` in a view that sizes to it like a label but lets the user select and copy it.
fn selectable(mtm: MainThreadMarker, text: &NSAttributedString) -> Retained<UITextView> {
    let view = UITextView::new(mtm);
    view.setEditable(false);
    view.setSelectable(true);
    view.setScrollEnabled(false);
    view.setBackgroundColor(Some(&UIColor::clearColor()));
    view.setTextContainerInset(UIEdgeInsets {
        top: 0.0,
        left: 0.0,
        bottom: 0.0,
        right: 0.0,
    });
    view.textContainer().setLineFragmentPadding(0.0);
    view.setAttributedText(Some(text));
    view
}

fn code_box(mtm: MainThreadMarker, code: &str) -> Retained<UIView> {
    let style = NSMutableParagraphStyle::new();
    let text = selectable(
        mtm,
        &piece(code, &Text::Footnote.mono(), &UIColor::labelColor(), None, &style),
    );
    text.setTranslatesAutoresizingMaskIntoConstraints(false);
    let view = UIView::new(mtm);
    view.setBackgroundColor(Some(&UIColor::secondarySystemBackgroundColor()));
    round(&view, 10.0);
    view.addSubview(&text);
    activate(&[
        text.topAnchor()
            .constraintEqualToAnchor_constant(&view.topAnchor(), 10.0),
        text.bottomAnchor()
            .constraintEqualToAnchor_constant(&view.bottomAnchor(), -10.0),
        text.leadingAnchor()
            .constraintEqualToAnchor_constant(&view.leadingAnchor(), 12.0),
        text.trailingAnchor()
            .constraintEqualToAnchor_constant(&view.trailingAnchor(), -12.0),
    ]);
    view
}
