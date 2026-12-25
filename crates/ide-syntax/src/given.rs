//! Colours that something else than this crate's grammars works out (E554): they come for a range of bytes, and between
//! two answers they move along with the edits as those of a parse do.

use std::ops::Range;

use ide_document::{Change, Text};
use ide_theme::Code;

use crate::colours::{Colours, after, before};
use crate::grammar::Grammar;
use crate::highlight::{LineSpans, Span, embed, spread};
use crate::position::{line_at, utf16};

/// The colours of one document's lines.
#[derive(Debug, Default)]
pub struct GivenColours {
    colours: Colours,
}

/// The colours of a range, cut into lines; made away from the main thread.
#[derive(Debug)]
pub struct GivenLines {
    /// How many lines the text has.
    count: usize,
    first: usize,
    lines: Vec<Vec<Span>>,
    /// The column of the first line the range starts at.
    head: u32,
    /// The column of the last line the range ends at.
    tail: u32,
}

impl GivenLines {
    /// The `spans` of `text`, which are complete for its bytes `range`, in order and without overlaps. Over them lie the
    /// colours of the `embedded` stretches, each with the name of its language; one nobody here knows stays as given.
    pub fn new<'a>(
        text: &Text,
        range: &Range<usize>,
        spans: impl IntoIterator<Item = (Range<usize>, Code)>,
        embedded: impl IntoIterator<Item = (Range<usize>, &'a str)>,
    ) -> GivenLines {
        let known = embedded
            .into_iter()
            .filter_map(|(bytes, name)| Some((bytes, Grammar::named(name)?)));
        let spans = embed(text, range, spans, known);
        let first = line_at(text, range.start);
        // An empty line at the text's end holds no byte of the range, which covers it all the same.
        let last = if range.end >= text.rope().len_bytes() {
            text.line_count().saturating_sub(1).max(first)
        } else {
            line_at(text, range.end.saturating_sub(1).max(range.start))
        };
        let mut lines = vec![Vec::new(); last + 1 - first];
        for (bytes, code) in spans {
            spread(text, &(first..last + 1), &bytes, code, &mut lines);
        }
        let column = |line: usize, byte: usize| {
            let start = utf16(text, text.rope().line_to_byte(line));
            u32::try_from(utf16(text, byte).saturating_sub(start)).unwrap_or(u32::MAX)
        };
        GivenLines {
            count: text.line_count(),
            first,
            lines,
            head: column(first, range.start),
            tail: column(last, range.end),
        }
    }
}

impl GivenColours {
    /// What the columns of `line` hold; `None` until its colours came.
    pub fn line(&self, line: usize) -> Option<&[Span]> {
        self.colours.line(line)
    }

    pub fn edited(&mut self, change: &Change) {
        self.colours.edited(change);
    }

    /// Takes colours of the text as it is now; the lines that look otherwise than before.
    pub fn take(&mut self, given: GivenLines) -> Vec<Range<usize>> {
        let GivenLines {
            count,
            first,
            mut lines,
            head,
            tail,
        } = given;
        self.colours.fit(count);
        let last = first + lines.len().saturating_sub(1);
        if let Some(spans) = lines.first_mut()
            && let Some(known) = self.colours.line(first)
        {
            spans.splice(0..0, before(known, head));
        }
        if let Some(spans) = lines.last_mut()
            && let Some(known) = self.colours.line(last)
        {
            spans.extend(after(known, tail, tail));
        }
        let lines: Vec<LineSpans> = lines.into_iter().map(|spans| Some(spans.into_boxed_slice())).collect();
        self.colours.set(first, lines)
    }
}

#[cfg(test)]
mod tests {
    use ide_document::{Document, Edit};

    use super::*;

    fn shown(colours: &GivenColours, line: usize) -> Vec<(u32, u32, Code)> {
        let spans = colours.line(line).unwrap_or_default();
        spans.iter().map(|span| (span.start, span.end, span.code)).collect()
    }

    fn all(text: &Text, spans: &[(Range<usize>, Code)]) -> GivenLines {
        GivenLines::new(text, &(0..text.rope().len_bytes()), spans.iter().cloned(), [])
    }

    #[test]
    fn a_stretch_over_lines_ends_before_each_line_break() {
        let text = Text::new("é /* a\r\nb */ c\n");
        let mut colours = GivenColours::default();
        let changed = colours.take(all(&text, &[(3..13, Code::Comment)]));
        assert_eq!(changed.first(), Some(&(0..3)));
        assert_eq!(shown(&colours, 0), [(2, 6, Code::Comment)]);
        assert_eq!(shown(&colours, 1), [(0, 4, Code::Comment)]);
        assert!(shown(&colours, 2).is_empty());
    }

    #[test]
    fn a_range_within_lines_leaves_what_is_beside_it() {
        let text = Text::new("one two three");
        let mut colours = GivenColours::default();
        colours.take(all(
            &text,
            &[(0..3, Code::Keyword), (4..7, Code::String), (8..13, Code::Number)],
        ));
        colours.take(GivenLines::new(&text, &(4..7), [(4..7, Code::Type)], []));
        assert_eq!(
            shown(&colours, 0),
            [(0, 3, Code::Keyword), (4, 7, Code::Type), (8, 13, Code::Number)]
        );
    }

    #[test]
    fn embedded_languages_lie_over_what_is_given_around_them() {
        let text = Text::new("<a>\nlet b = 'c';\n</a> one two");
        let given = [(0..3, Code::Type), (4..16, Code::Comment), (22..29, Code::Comment)];
        let embedded = [(3..17, "ts"), (22..29, "nobody's")];
        let mut colours = GivenColours::default();
        colours.take(GivenLines::new(&text, &(0..29), given, embedded));
        assert_eq!(shown(&colours, 0), [(0, 3, Code::Type)]);
        let script = shown(&colours, 1);
        assert_eq!(script.first(), Some(&(0, 3, Code::Keyword)));
        assert!(script.contains(&(8, 11, Code::String)), "{script:?}");
        assert!(script.iter().all(|(_, _, code)| *code != Code::Comment), "{script:?}");
        assert_eq!(shown(&colours, 2), [(5, 12, Code::Comment)]);

        let half = GivenLines::new(&text, &(12..29), [], [(3..17, "ts")]);
        colours.take(half);
        assert_eq!(shown(&colours, 1).first(), Some(&(0, 3, Code::Keyword)));
    }

    #[test]
    fn colours_move_with_an_edit_until_new_ones_come() {
        let mut document = Document::untitled("let a\nlet b");
        let mut colours = GivenColours::default();
        colours.take(all(document.text(), &[(0..3, Code::Keyword), (6..9, Code::Keyword)]));
        let change = document
            .apply(Edit {
                range_utf16: 0..0,
                text: "\n  ".into(),
            })
            .unwrap();
        colours.edited(&change);
        assert_eq!(shown(&colours, 1), [(2, 5, Code::Keyword)]);
        assert_eq!(shown(&colours, 2), [(0, 3, Code::Keyword)]);
    }
}
