//! The text of a diff's line as its cells show it: tabs as spaces and very long lines cut, with the marks moved along.

use std::ops::Range;

use ide_git::Line;
use objc2_foundation::NSRange;

use super::model::Room;

/// Longer lines are cut on screen, so a minified file does not make one row as wide as a city.
const MAX_SHOWN_CHARS: usize = 2000;
const TAB_WIDTH: usize = 4;

/// A line as the table shows it: tabs as spaces, no carriage return, cut when very long.
#[cfg(test)]
fn shown(line: &Line) -> String {
    shown_map(&line.text()).0
}

/// `text` as the table shows it, tabs as spaces, no carriage return, cut when very long; with the byte offset in `text` and the UTF-16 offset in the shown text of each character kept
/// and, last, of the end of both.
pub(crate) fn shown_map(text: &str) -> (String, Vec<(usize, usize)>) {
    let text = text.trim_end_matches('\r');
    let mut out = String::with_capacity(text.len().min(MAX_SHOWN_CHARS));
    let mut map = Vec::new();
    let mut units = 0;
    for (at, c) in text.char_indices() {
        map.push((at, units));
        if c == '\t' {
            out.push_str(&" ".repeat(TAB_WIDTH));
            units += TAB_WIDTH;
        } else {
            out.push(c);
            units += c.len_utf16();
        }
        if out.len() >= MAX_SHOWN_CHARS {
            map.push((at + c.len_utf8(), units));
            out.push('…');
            return (out, map);
        }
    }
    map.push((text.len(), units));
    (out, map)
}

/// The UTF-16 ranges of the shown text that the byte ranges `ranges` of a line's text cover, without what was cut.
pub(crate) fn shown_ranges(map: &[(usize, usize)], ranges: &[Range<usize>]) -> Vec<NSRange> {
    let end = map.last().map_or(0, |&(_, units)| units);
    let unit = |byte: usize| {
        map.get(map.partition_point(|&(at, _)| at < byte))
            .map_or(end, |&(_, units)| units)
    };
    ranges
        .iter()
        .map(|range| (unit(range.start), unit(range.end)))
        .filter(|(start, end)| start < end)
        .map(|(start, end)| NSRange::new(start, end - start))
        .collect()
}

/// How many characters [`shown`] makes of `line`, without building the text.
pub(crate) fn shown_chars(line: &Line) -> usize {
    let text = line.text();
    let text = text.trim_end_matches('\r');
    let (mut bytes, mut chars) = (0, 0);
    for c in text.chars() {
        if c == '\t' {
            bytes += TAB_WIDTH;
            chars += TAB_WIDTH;
        } else {
            bytes += c.len_utf8();
            chars += 1;
        }
        if bytes >= MAX_SHOWN_CHARS {
            return chars + 1;
        }
    }
    chars
}

/// The room the shown text of `line` takes where it wraps, without building the text.
pub(crate) fn room(line: &Line) -> Room {
    let text = line.text();
    let (mut room, mut bytes) = (Room::default(), 0);
    for c in text.trim_end_matches('\r').chars() {
        if c == '\t' {
            room.add(' ', TAB_WIDTH);
            bytes += TAB_WIDTH;
        } else {
            room.add(c, 1);
            bytes += c.len_utf8();
        }
        if bytes >= MAX_SHOWN_CHARS {
            room.add('…', 1);
            break;
        }
    }
    room
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_git::LineKind;

    fn line(kind: LineKind, text: &str) -> Line {
        Line {
            kind,
            old_number: Some(1),
            new_number: Some(1),
            content: text.as_bytes().to_vec(),
            missing_newline: false,
        }
    }

    #[test]
    fn tabs_become_spaces_and_a_carriage_return_goes() {
        assert_eq!(shown(&line(LineKind::Context, "\tx\r")), "    x");
        let long = "a".repeat(MAX_SHOWN_CHARS * 2);
        assert_eq!(
            shown(&line(LineKind::Added, &long)).chars().count(),
            MAX_SHOWN_CHARS + 1
        );
    }

    #[test]
    fn marked_bytes_follow_tabs_wide_characters_and_the_cut() {
        let (text, map) = shown_map("\tgrüße = 𝄞x;\r");
        assert_eq!(text, "    grüße = 𝄞x;");
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let pick = |range: NSRange| String::from_utf16_lossy(&utf16[range.location..range.location + range.length]);
        let source = "\tgrüße = 𝄞x;\r";
        let word = source.find("grüße").unwrap();
        let clef = source.find('𝄞').unwrap();
        let ranges = shown_ranges(&map, &[word..word + "grüße".len(), clef..clef + 5, 0..1]);
        let picked: Vec<String> = ranges.into_iter().map(pick).collect();
        assert_eq!(picked, ["grüße", "𝄞x", "    "]);
        let long = format!("{}tail", "a".repeat(MAX_SHOWN_CHARS));
        let (_, map) = shown_map(&long);
        assert!(
            shown_ranges(
                &map,
                &[Range {
                    start: MAX_SHOWN_CHARS,
                    end: MAX_SHOWN_CHARS + 4
                }]
            )
            .is_empty()
        );
        assert_eq!(
            shown_ranges(
                &map,
                &[Range {
                    start: MAX_SHOWN_CHARS - 2,
                    end: MAX_SHOWN_CHARS + 4
                }]
            ),
            [NSRange::new(MAX_SHOWN_CHARS - 2, 2)]
        );
    }

    #[test]
    fn the_width_of_a_line_is_that_of_its_shown_text() {
        let long_tabs = "\t".repeat(MAX_SHOWN_CHARS);
        let long_wide = "ü".repeat(MAX_SHOWN_CHARS);
        for text in [
            "",
            "x",
            "\tx\r",
            "a\tb\tc",
            "grüße\r\r",
            long_tabs.as_str(),
            long_wide.as_str(),
        ] {
            let context = line(LineKind::Context, text);
            assert_eq!(shown_chars(&context), shown(&context).chars().count(), "{text:?}");
            let mut takes = Room::default();
            shown(&context).chars().for_each(|c| takes.add(c, 1));
            assert_eq!(room(&context), takes, "{text:?}");
        }
        let long = line(LineKind::Added, &"a".repeat(MAX_SHOWN_CHARS * 2));
        assert_eq!(shown_chars(&long), shown(&long).chars().count());
    }
}
