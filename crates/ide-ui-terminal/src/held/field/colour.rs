//! The colours of the command in the input field (F92), as Warp draws them: the command, its subcommands, options,
//! variables and operators each in a colour of the terminal's theme, other arguments in the text's, and a command the
//! shell cannot run with a dashed red underline. They are rendering attributes, which leave the text and its undo
//! alone.

use std::ops::Range;

use ide_suggest::{Highlight, Part};
use ide_terminal::Rgb;
use ide_ui_terminal_render::constant;
use ide_ui_terminal_render::palette::Theme;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSColor, NSForegroundColorAttributeName, NSTextContentStorage, NSTextElementProvider, NSTextInputClient,
    NSTextRange, NSUnderlineColorAttributeName, NSUnderlineStyle, NSUnderlineStyleAttributeName,
};
use objc2_foundation::{NSNumber, NSRange};

use super::InputField;

/// The colours the field draws its text in, from the terminal's theme.
pub(crate) struct Colours {
    pub(crate) text: Retained<NSColor>,
    pub(crate) ghost: Retained<NSColor>,
    command: Retained<NSColor>,
    subcommand: Retained<NSColor>,
    option: Retained<NSColor>,
    variable: Retained<NSColor>,
    operator: Retained<NSColor>,
    error: Retained<NSColor>,
}

/// `colour` as AppKit draws it.
pub(crate) fn ns_colour(colour: Rgb) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(
        f64::from(colour.r) / 255.0,
        f64::from(colour.g) / 255.0,
        f64::from(colour.b) / 255.0,
        1.0,
    )
}

impl Colours {
    /// The colours of `theme`, kept readable on its background as the terminal keeps its text.
    pub(crate) fn of(theme: &Theme) -> Colours {
        use ide_ui_terminal_render::tint::{Kind, colour};
        let palette = &theme.palette;
        let ground = palette.background;
        let of = |kind: Kind| ns_colour(colour(theme, kind));
        Colours {
            text: ns_colour(palette.foreground),
            ghost: ns_colour(palette.foreground.mix(ground, ide_ui_terminal_render::ghost::SHARE)),
            command: of(Kind::Command),
            subcommand: of(Kind::Subcommand),
            option: of(Kind::Option),
            variable: of(Kind::Variable),
            operator: of(Kind::Operator),
            error: ns_colour(ide_ui_terminal_render::tint::error(theme)),
        }
    }

    fn of_part(&self, part: Part) -> Option<&NSColor> {
        match part {
            Part::Command => Some(&self.command),
            Part::Subcommand => Some(&self.subcommand),
            Part::Option => Some(&self.option),
            Part::Variable => Some(&self.variable),
            Part::Operator => Some(&self.operator),
            Part::Unknown | Part::Argument => None,
        }
    }
}

/// The UTF-16 offset of byte `byte` in `text`.
fn utf16_at(text: &str, byte: usize) -> usize {
    text.get(..byte).map_or(0, |head| head.encode_utf16().count())
}

fn text_range(content: &NSTextContentStorage, range: Range<usize>) -> Option<Retained<NSTextRange>> {
    let start = content.documentRange().location();
    let from = content.locationFromLocation_withOffset(&start, isize::try_from(range.start).ok()?)?;
    let to = content.locationFromLocation_withOffset(&start, isize::try_from(range.end).ok()?)?;
    NSTextRange::initWithLocation_endLocation(NSTextRange::alloc(), &from, Some(&to))
}

/// What [`InputField::paint`] shows of a highlight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Marks {
    /// The colours of the command's parts.
    pub(crate) colours: bool,
    /// A dashed line under what the shell cannot run.
    pub(crate) underline: bool,
}

impl Marks {
    /// Neither.
    pub(crate) const NONE: Marks = Marks {
        colours: false,
        underline: false,
    };
}

impl InputField {
    /// Draws `text` with what `marks` asks of `highlight`; without a highlight in the text's colour alone.
    pub(crate) fn paint(&self, text: &str, highlight: Option<&Highlight>, marks: Marks) {
        let Marks { colours, underline } = marks;
        let (Some(layout), Some(content), Some(storage)) = (
            self.text.textLayoutManager(),
            self.text.textContentStorage(),
            // SAFETY: The text view's own storage, read and given attributes on the main thread only.
            unsafe { self.text.textStorage() },
        ) else {
            return;
        };
        let whole = content.documentRange();
        let foreground = constant!(NSForegroundColorAttributeName);
        let underline_style = constant!(NSUnderlineStyleAttributeName);
        let underline_colour = constant!(NSUnderlineColorAttributeName);
        layout.removeRenderingAttribute_forTextRange(foreground, &whole);
        // TextKit 2 draws a colour from the rendering attributes but no underline, so that one goes into the text.
        let marked = self.text.hasMarkedText();
        let length = storage.length();
        if !marked {
            storage.beginEditing();
            for key in [underline_style, underline_colour] {
                storage.removeAttribute_range(key, NSRange::new(0, length));
            }
        }
        let palette = self.colours.borrow();
        let dashed: Retained<AnyObject> =
            NSNumber::new_isize(NSUnderlineStyle::Single.0 | NSUnderlineStyle::PatternDash.0).into();
        for span in highlight.map_or(&[][..], |highlight| &highlight.spans) {
            let utf16 = utf16_at(text, span.range.start)..utf16_at(text, span.range.end);
            if utf16.end > length {
                continue;
            }
            if colours
                && let Some(colour) = palette.of_part(span.part)
                && let Some(range) = text_range(&content, utf16.clone())
            {
                let colour: &AnyObject = colour;
                // SAFETY: The value of the foreground colour attribute is a colour.
                unsafe { layout.addRenderingAttribute_value_forTextRange(foreground, Some(colour), &range) };
            }
            if underline && !marked && span.part == Part::Unknown {
                let range = NSRange::new(utf16.start, utf16.end - utf16.start);
                let red: &AnyObject = &palette.error;
                // SAFETY: The underline style is a number of `NSUnderlineStyle` bits, its colour a colour.
                unsafe {
                    storage.addAttribute_value_range(underline_style, &dashed, range);
                    storage.addAttribute_value_range(underline_colour, red, range);
                }
            }
        }
        if !marked {
            storage.endEditing();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_offsets_become_utf16_offsets() {
        assert_eq!(utf16_at("echo ä 😀 x", 0), 0);
        assert_eq!(utf16_at("echo ä 😀 x", "echo ä".len()), 6);
        assert_eq!(utf16_at("echo ä 😀 x", "echo ä 😀".len()), 9);
    }
}
