//! Markdown coloured while it is typed, by the source view's colours of the shared Markdown parser. Only attributes of
//! the text storage change, never its string. The text storage tells where an edit lies, so only the top-level blocks
//! around it are parsed again, and only the stretch whose colours changed is coloured anew.

use std::ops::Range;

use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_app_kit::{NSColor, NSFontManager, NSFontTraitMask, NSTextInputClient, NSTextStorage};
use objc2_foundation::NSRange;
use splat_markdown::highlight::{Style, changed_region, changed_region_in};
use splat_markdown::incremental::{Parsed, parse_and_color, reparse_edit_and_color};
use splat_markdown::text::{Byte, Utf16Cursor, byte_at_u16_exact};

use super::ComposeField;
use crate::attrs::{Attribute, add_attribute};
use crate::style;

/// How the text changed since its colours were computed, in UTF-16 units as the text storage counts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Since {
    Unchanged,
    /// The units `old` of the coloured text are the units `old.start..new_end` of the text now.
    Edit {
        old: Range<usize>,
        new_end: usize,
    },
    #[default]
    Unknown,
}

impl Since {
    /// Takes in the edit that replaced the units `r` of the text as it was with `added` units.
    fn merge(&mut self, r: &Range<usize>, added: usize) {
        *self = match std::mem::take(self) {
            Since::Unchanged => Since::Edit {
                old: r.clone(),
                new_end: r.start + added,
            },
            Since::Edit { old, new_end } => {
                let end = r.end.max(new_end);
                Since::Edit {
                    old: r.start.min(old.start)..old.end + (end - new_end),
                    new_end: end - r.end + r.start + added,
                }
            }
            Since::Unknown => Since::Unknown,
        };
    }
}

/// The parsed text the colours of a field were computed from, and how its text changed since.
#[derive(Default)]
pub(super) struct Colours {
    parsed: Option<Parsed>,
    /// The length of the parsed text in UTF-16 units.
    units: usize,
    since: Since,
}

impl Colours {
    /// Takes in an edit of the text storage: `range` of the text now replaced `range.length - delta` units.
    pub(super) fn edited(&mut self, range: NSRange, delta: isize) {
        let removed = range.length.saturating_add_signed(-delta);
        self.since
            .merge(&(range.location..range.location + removed), range.length);
    }

    /// Has the next colouring parse and colour the whole text.
    fn forget(&mut self) {
        self.since = Since::Unknown;
    }

    /// Parses the text again, which is `units` long and whose units in a range `piece` gives, all of it `whole`; the
    /// bytes of the new text whose colours are to be set again, `None` where nothing changed.
    fn follow(
        &mut self,
        units: usize,
        piece: impl FnOnce(Range<usize>) -> String,
        whole: impl FnOnce() -> String,
    ) -> Option<Range<Byte>> {
        let since = std::mem::replace(&mut self.since, Since::Unchanged);
        let old = self.parsed.take();
        let followed = match (old, since) {
            (Some(old), Since::Unchanged) if self.units == units => {
                self.parsed = Some(old);
                return None;
            }
            (Some(old), Since::Edit { old: r, new_end })
                if r.end <= self.units && self.units - r.len() + (new_end - r.start) == units =>
            {
                let with = piece(r.start..new_end);
                reparsed(old, &r, &with)
            }
            _ => None,
        };
        let (parsed, region) = followed.unwrap_or_else(|| {
            let text = whole();
            let parsed = parse_and_color(&text);
            (parsed, Byte::new(0)..Byte::new(text.len()))
        });
        debug_assert_eq!(
            splat_markdown::text::utf16_len(parsed.doc.text()),
            units,
            "the parse follows the text"
        );
        self.units = units;
        self.parsed = Some(parsed);
        Some(region)
    }
}

/// `old` after its units `r` were replaced `with`, and the bytes whose colours changed, the new text among them; `None`
/// where `r` does not lie on characters of the old text.
fn reparsed(old: Parsed, r: &Range<usize>, with: &str) -> Option<(Parsed, Range<Byte>)> {
    let text = old.doc.shared_text();
    let start = byte_at_u16_exact(&text, Byte::new(0), r.start)?;
    let end = byte_at_u16_exact(&text, start, r.len())?;
    let Parsed { doc, spans, .. } = old;
    let parsed = match reparse_edit_and_color(doc, &spans, start..end, with) {
        Ok(parsed) => parsed,
        Err(_) => parse_and_color(&[&text[..start.get()], with, &text[end.get()..]].concat()),
    };
    let new = parsed.doc.text();
    let region = parsed
        .splice
        .as_ref()
        .filter(|_| parsed.kept_colors)
        .and_then(|s| changed_region_in(&text, &spans, new, &parsed.spans, &s.window, s.delta))
        .unwrap_or_else(|| changed_region(&text, &spans, new, &parsed.spans));
    // The parser places an edit inside a run of equal characters at its end, the text storage where it was typed.
    let typed = start..start + with.len();
    let region = region.start.min(typed.start)..region.end.max(typed.end);
    Some((parsed, region))
}

/// The UTF-16 ranges of `region` of `text` and of its styled `spans` in it, counted in one pass.
fn in_units(text: &str, spans: &[(Range<Byte>, Style)], region: &Range<Byte>) -> (NSRange, Vec<(NSRange, Style)>) {
    let first = spans.partition_point(|(r, _)| r.end <= region.start);
    let mut cursor = Utf16Cursor::new(text);
    let from = cursor.at(region.start);
    let mut styled = Vec::new();
    for (r, look) in spans[first..].iter().take_while(|(r, _)| r.start < region.end) {
        let start = cursor.at(r.start.max(region.start));
        let end = cursor.at(r.end.min(region.end));
        styled.push((NSRange::new(start.get(), end - start), *look));
    }
    let to = cursor.at(region.end);
    (NSRange::new(from.get(), to - from), styled)
}

impl ComposeField {
    /// Takes in an edit of the text's characters, which the text storage reports as it processes it.
    pub(crate) fn storage_edited(&self, range: NSRange, delta: isize) {
        self.colours.borrow_mut().edited(range, delta);
    }

    /// Colours the Markdown of the whole text anew, where the field's setup asks for it.
    pub(crate) fn colour_all(&self) {
        self.colours.borrow_mut().forget();
        self.colour();
    }

    /// Colours the Markdown of what changed since the last colouring, where the field's setup asks for it.
    pub(crate) fn colour(&self) {
        // Marked text carries the input method's own attributes until it is committed.
        if !self.setup.markdown || self.text_view.hasMarkedText() {
            return;
        }
        // SAFETY: A text view keeps its text storage alive as long as it lives.
        let Some(storage) = (unsafe { self.text_view.textStorage() }) else {
            return;
        };
        // Out of the cell while the storage processes the new attributes, which tells the delegate of them.
        let mut colours = self.colours.take();
        if !self.follows_edits(&storage) {
            colours.forget();
        }
        let string = storage.string();
        let region = colours.follow(
            storage.length(),
            |r| string.substringWithRange(NSRange::new(r.start, r.len())).to_string(),
            || string.to_string(),
        );
        if let (Some(region), Some(parsed)) = (region, &colours.parsed) {
            self.paint(&storage, parsed, &region);
        }
        *self.colours.borrow_mut() = colours;
    }

    /// Whether the field hears of the edits of `storage`; it does from now on.
    fn follows_edits(&self, storage: &NSTextStorage) -> bool {
        let ours: &AnyObject = &self.target;
        let follows = storage.delegate().is_some_and(|delegate| {
            let delegate: &AnyObject = delegate.as_ref();
            std::ptr::eq(delegate, ours)
        });
        if !follows {
            storage.setDelegate(Some(ProtocolObject::from_ref(&*self.target)));
        }
        follows
    }

    /// Sets the look of `region` of the text of `parsed`, which `storage` holds.
    fn paint(&self, storage: &NSTextStorage, parsed: &Parsed, region: &Range<Byte>) {
        let (whole, styled) = in_units(parsed.doc.text(), &parsed.spans, region);
        if whole.location + whole.length > storage.length() {
            return;
        }
        let body = style::chat_body();
        let manager = NSFontManager::sharedFontManager(self.mtm);
        storage.beginEditing();
        add_attribute(storage, &Attribute::font(&body), whole);
        add_attribute(storage, &Attribute::foreground(&NSColor::labelColor()), whole);
        for (at, look) in styled {
            if let Some(token) = look.token {
                add_attribute(storage, &Attribute::foreground(&style::token_color(token)), at);
            }
            if look.bold || look.italic {
                let mut font = body.clone();
                if look.bold {
                    font = manager.convertFont_toHaveTrait(&font, NSFontTraitMask::BoldFontMask);
                }
                if look.italic {
                    font = manager.convertFont_toHaveTrait(&font, NSFontTraitMask::ItalicFontMask);
                }
                add_attribute(storage, &Attribute::font(&font), at);
            }
        }
        storage.endEditing();
    }
}

#[cfg(test)]
#[path = "colour_tests.rs"]
mod tests;
