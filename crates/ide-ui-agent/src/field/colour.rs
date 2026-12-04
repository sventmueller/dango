//! Markdown coloured while it is typed, by the source view's colours of the shared Markdown parser. Only attributes of
//! the text storage change, never its string.

use std::ops::Range;

use objc2_app_kit::{NSColor, NSFontManager, NSFontTraitMask, NSTextInputClient};
use objc2_foundation::NSRange;
use splat_markdown::highlight::{Style, highlight};

use super::ComposeField;
use crate::attrs::{Attribute, add_attribute, utf16_range};
use crate::style;

/// The styled byte ranges of `text`, plain text left out.
fn spans(text: &str) -> Vec<(Range<usize>, Style)> {
    let doc = splat_markdown::reader::parse(text);
    highlight(&doc)
        .into_iter()
        .map(|(range, style)| (splat_markdown::text::offsets(&range), style))
        .collect()
}

impl ComposeField {
    /// Colours the Markdown of the text, where the field's setup asks for it.
    pub(crate) fn colour(&self) {
        // Marked text carries the input method's own attributes until it is committed.
        if !self.setup.markdown || self.text_view.hasMarkedText() {
            return;
        }
        // SAFETY: A text view keeps its text storage alive as long as it lives.
        let Some(storage) = (unsafe { self.text_view.textStorage() }) else {
            return;
        };
        let text = storage.string().to_string();
        let body = style::chat_body();
        let manager = NSFontManager::sharedFontManager(self.mtm);
        storage.beginEditing();
        let whole = NSRange::new(0, storage.length());
        add_attribute(&storage, &Attribute::font(&body), whole);
        add_attribute(&storage, &Attribute::foreground(&NSColor::labelColor()), whole);
        for (range, look) in spans(&text) {
            let at = utf16_range(&text, range.start, range.end, 0);
            if let Some(token) = look.token {
                add_attribute(&storage, &Attribute::foreground(&style::token_color(token)), at);
            }
            if look.bold || look.italic {
                let mut font = body.clone();
                if look.bold {
                    font = manager.convertFont_toHaveTrait(&font, NSFontTraitMask::BoldFontMask);
                }
                if look.italic {
                    font = manager.convertFont_toHaveTrait(&font, NSFontTraitMask::ItalicFontMask);
                }
                add_attribute(&storage, &Attribute::font(&font), at);
            }
        }
        storage.endEditing();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use splat_markdown::highlight::Token;

    fn styled(text: &str) -> Vec<(&str, Style)> {
        spans(text).into_iter().map(|(r, s)| (&text[r], s)).collect()
    }

    #[test]
    fn headings_emphasis_code_and_list_markers_are_styled_and_plain_text_is_not() {
        let text = "# Goal\n\nSome *new* text with `code`.\n\n- one\n";
        let found = styled(text);
        assert!(
            found
                .iter()
                .any(|(s, l)| s.contains("Goal") && l.token == Some(Token::Heading) && l.bold)
        );
        assert!(found.iter().any(|(s, l)| *s == "new" && l.italic));
        assert!(
            found
                .iter()
                .any(|(s, l)| s.contains("code") && l.token == Some(Token::Code))
        );
        assert!(
            found
                .iter()
                .any(|(s, l)| s.starts_with('-') && l.token == Some(Token::ListMarker))
        );
        assert!(
            !found.iter().any(|(s, _)| s.contains("Some")),
            "plain text keeps its look"
        );
    }

    #[test]
    fn ranges_lie_on_character_boundaries_of_the_text() {
        let text = "## Übersicht für 🎉\n\n**fett** und _kursiv_\n";
        for (range, _) in spans(text) {
            assert!(text.is_char_boundary(range.start) && text.is_char_boundary(range.end));
        }
    }
}
