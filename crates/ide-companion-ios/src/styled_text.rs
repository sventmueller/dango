//! The spans of a message as attributed text, and the view that shows it.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadMarker};
use objc2_foundation::{NSAttributedString, NSDictionary, NSMutableAttributedString, NSRange, NSString};
use objc2_ui_kit::{
    NSMutableParagraphStyle, NSTextAlignment, UIColor, UIEdgeInsets, UIFont, UIFontDescriptorSymbolicTraits, UITextView,
};

use crate::appearance::ns;
use crate::markdown::{Span, Style};
use crate::view_kit::Text;

pub(crate) fn inline(spans: &[Span], base: Text, colour: &UIColor) -> Retained<NSMutableAttributedString> {
    aligned(spans, base, colour, NSTextAlignment::Natural)
}

pub(crate) fn aligned(
    spans: &[Span],
    base: Text,
    colour: &UIColor,
    alignment: NSTextAlignment,
) -> Retained<NSMutableAttributedString> {
    let run = NSMutableAttributedString::new();
    let style = paragraph(0.0, 0.0);
    style.setAlignment(alignment);
    append(&run, spans, base, colour, &style);
    run
}

pub(crate) fn paragraph(indent: f64, after: f64) -> Retained<NSMutableParagraphStyle> {
    let style = NSMutableParagraphStyle::new();
    style.setFirstLineHeadIndent(indent);
    style.setHeadIndent(indent);
    style.setParagraphSpacing(after);
    style
}

/// Adds `spans` to `run` as a paragraph of their own.
pub(crate) fn append(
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
        let from = run.length();
        run.appendAttributedString(&piece(&span.text, &font, colour, background, style));
        if let Some(link) = &span.link {
            let range = NSRange::new(from, run.length() - from);
            // SAFETY: the attribute's name is a string UIKit exports, a link's value may be a string, and the range is
            // that of the text just added.
            unsafe { run.addAttribute_value_range(objc2_ui_kit::NSLinkAttributeName, &ns(link), range) };
        }
    }
}

pub(crate) fn piece(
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

/// `text` in a view that sizes to it like a label but lets the user select and copy it.
pub(crate) fn selectable(mtm: MainThreadMarker, text: &NSAttributedString) -> Retained<UITextView> {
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
