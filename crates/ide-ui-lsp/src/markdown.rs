//! The Markdown of hover texts as styled text: code blocks and code spans in the code font, headings and `**bold**`
//! in bold, emphasis and links as their text, images left out and HTML's entities for `<`, `>`, `&` and quotes read.
//! Hover texts use little else, so this is no full Markdown reader.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, Message};
use objc2_app_kit::{NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName};
use objc2_foundation::{NSAttributedString, NSDictionary, NSMutableAttributedString, NSString};

use ide_ui_common::constant;
use ide_ui_common::paint;
use ide_ui_common::ui_size::{font_like, scaled};
use ide_ui_common::util::ns;

/// How a piece of text looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Style {
    Text,
    Bold,
    Code,
}

/// The pieces of `markdown` with their styles; lines keep their breaks, blank runs shrink to one.
fn pieces(markdown: &str) -> Vec<(String, Style)> {
    let mut out: Vec<(String, Style)> = vec![];
    let mut in_code = false;
    let mut blank = true;
    for line in markdown.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            out.push((format!("{line}\n"), Style::Code));
            blank = false;
            continue;
        }
        if trimmed.is_empty() || trimmed.chars().all(|c| c == '-' || c == '*' || c == '_') && trimmed.len() >= 3 {
            if !blank {
                out.push(("\n".into(), Style::Text));
                blank = true;
            }
            continue;
        }
        blank = false;
        if let Some(heading) = trimmed.strip_prefix('#') {
            out.extend(
                inline(heading.trim_start_matches('#').trim())
                    .into_iter()
                    .map(|(piece, style)| match style {
                        Style::Text => (piece, Style::Bold),
                        _ => (piece, style),
                    }),
            );
            out.push(("\n".into(), Style::Text));
            continue;
        }
        out.extend(inline(line));
        out.push(("\n".into(), Style::Text));
    }
    while out.last().is_some_and(|(text, _)| text.trim().is_empty()) {
        out.pop();
    }
    if let Some((last, _)) = out.last_mut() {
        while last.ends_with('\n') {
            last.pop();
        }
    }
    out
}

/// The code spans, bold runs, emphasis, links, images, entities and escapes of one line.
fn inline(line: &str) -> Vec<(String, Style)> {
    let mut out = vec![];
    let mut text = String::new();
    let mut chars = line.chars().peekable();
    let mut bold = false;
    let mut emphasis = false;
    let mut underscored = false;
    let mut before: Option<char> = None;
    let flush = |text: &mut String, out: &mut Vec<(String, Style)>, bold: bool| {
        if !text.is_empty() {
            out.push((std::mem::take(text), if bold { Style::Bold } else { Style::Text }));
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek().is_some_and(char::is_ascii_punctuation) => {
                text.extend(chars.next());
            }
            '_' if chars.peek() == Some(&'_') => {
                text.push('_');
                text.extend(chars.next());
            }
            '_' if underscored && !chars.peek().is_some_and(|c| c.is_alphanumeric()) => underscored = false,
            '_' if !before.is_some_and(char::is_alphanumeric)
                && chars.peek().is_some_and(|c| !c.is_whitespace())
                && closes_underscore(chars.clone()) =>
            {
                underscored = true;
            }
            '!' if chars.peek() == Some(&'[') && link(&chars.clone().skip(1).collect::<String>()).is_some() => {
                let rest: String = chars.clone().skip(1).collect();
                let end = link(&rest).map_or(0, |(_, end)| end);
                for _ in 0..=rest[..=end].chars().count() {
                    chars.next();
                }
                if text.is_empty() && out.is_empty() {
                    while chars.next_if(|c| *c == ' ').is_some() {}
                }
            }
            '&' => match entity(chars.clone()) {
                Some((decoded, len)) => {
                    text.push(decoded);
                    for _ in 0..len {
                        chars.next();
                    }
                }
                None => text.push('&'),
            },
            '`' => {
                flush(&mut text, &mut out, bold);
                let code: String = chars.by_ref().take_while(|c| *c != '`').collect();
                out.push((code, Style::Code));
            }
            '*' if chars.peek() == Some(&'*') => {
                chars.next();
                flush(&mut text, &mut out, bold);
                bold = !bold;
            }
            '*' if emphasis => emphasis = false,
            '*' if chars.peek().is_some_and(|c| !c.is_whitespace()) && closes(chars.clone()) => emphasis = true,
            '[' => {
                let rest: String = chars.clone().collect();
                match link(&rest) {
                    Some((close, end)) => {
                        flush(&mut text, &mut out, bold);
                        out.extend(inline(&rest[..close]).into_iter().map(|(piece, style)| match style {
                            Style::Text if bold => (piece, Style::Bold),
                            _ => (piece, style),
                        }));
                        for _ in 0..rest[..=end].chars().count() {
                            chars.next();
                        }
                    }
                    None => text.push('['),
                }
            }
            c => text.push(c),
        }
        before = Some(c);
    }
    flush(&mut text, &mut out, bold);
    out
}

/// Where the link ends whose text `rest` starts with, after its `[`: the byte offsets of its `](` and its `)`.
fn link(rest: &str) -> Option<(usize, usize)> {
    rest.find("](")
        .and_then(|close| rest[close..].find(')').map(|end| (close, close + end)))
}

/// Whether `rest`, what follows an opening `_`, has the `_` that ends its emphasis: after other text, and not inside
/// a word such as `snake_case`.
fn closes_underscore(rest: impl Iterator<Item = char>) -> bool {
    let rest: Vec<char> = rest.collect();
    (1..rest.len()).any(|at| {
        rest[at] == '_' && !rest[at - 1].is_whitespace() && !rest.get(at + 1).is_some_and(|c| c.is_alphanumeric())
    })
}

/// The character of the HTML entity that `rest`, what follows a `&`, starts with, and the entity's length after it.
fn entity(rest: impl Iterator<Item = char>) -> Option<(char, usize)> {
    let name: String = rest.take(6).collect();
    [
        ("lt;", '<'),
        ("gt;", '>'),
        ("amp;", '&'),
        ("quot;", '"'),
        ("apos;", '\''),
        ("#39;", '\''),
        ("nbsp;", '\u{a0}'),
    ]
    .into_iter()
    .find(|(entity, _)| name.starts_with(entity))
    .map(|(entity, c)| (c, entity.len()))
}

/// Whether `rest`, what follows an opening `*`, has the `*` that ends its emphasis.
fn closes(rest: impl Iterator<Item = char>) -> bool {
    let rest: String = rest.collect();
    rest.split_once('*')
        .is_some_and(|(inner, _)| !inner.is_empty() && !inner.ends_with(char::is_whitespace))
}

/// One line of `markdown` as plain text, without the marks of its code spans, bold runs, links and escapes.
pub(crate) fn plain(line: &str) -> String {
    inline(line).into_iter().map(|(text, _)| text).collect()
}

fn attributes(font: &NSFont, color: &NSColor) -> Retained<NSDictionary<NSString, AnyObject>> {
    NSDictionary::<NSString, AnyObject>::from_retained_objects(
        &[
            constant!(NSFontAttributeName),
            constant!(NSForegroundColorAttributeName),
        ],
        &[
            Retained::<AnyObject>::from(font.retain()),
            Retained::<AnyObject>::from(color.retain()),
        ],
    )
}

/// `markdown` as styled text of `size` points at the interface size.
pub(crate) fn attributed(markdown: &str, size: f64) -> Retained<NSAttributedString> {
    let result = NSMutableAttributedString::new();
    let text = attributes(&NSFont::systemFontOfSize(scaled(size)), &paint::text());
    let bold = attributes(&NSFont::boldSystemFontOfSize(scaled(size)), &paint::text());
    let code = attributes(&font_like(&crate::host::code_font(size - 0.5)), &paint::text());
    for (piece, style) in pieces(markdown) {
        let attributes = match style {
            Style::Text => &text,
            Style::Bold => &bold,
            Style::Code => &code,
        };
        // SAFETY: The dictionary holds a font and a colour under their keys.
        let part = unsafe {
            NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &ns(&piece), Some(attributes))
        };
        result.appendAttributedString(&part);
    }
    result.into_super()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(markdown: &str) -> Vec<(String, Style)> {
        pieces(markdown)
    }

    #[test]
    fn code_blocks_spans_bold_and_links_get_their_styles() {
        let parts = plain("```rust\nfn double(n: u32) -> u32\n```\n\n---\n\nDoubles **n**, see [docs](https://x).");
        assert_eq!(parts[0], ("fn double(n: u32) -> u32\n".into(), Style::Code));
        assert!(parts.contains(&("n".into(), Style::Bold)));
        let text: String = parts.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(text, "fn double(n: u32) -> u32\n\nDoubles n, see docs.");
    }

    #[test]
    fn a_code_span_in_a_link_text_is_code() {
        assert_eq!(
            plain("[`fmt.Sprintf` on pkg.go.dev](https://pkg.go.dev/fmt#Sprintf)"),
            [
                ("fmt.Sprintf".to_string(), Style::Code),
                (" on pkg.go.dev".to_string(), Style::Text)
            ]
        );
    }

    #[test]
    fn a_code_span_in_a_heading_is_code() {
        assert_eq!(
            plain("### function `add`\n\nprovided by `\"greet.h\"`")[..2],
            [("function ".to_string(), Style::Bold), ("add".to_string(), Style::Code)]
        );
    }

    #[test]
    fn emphasis_loses_its_stars_and_a_lone_star_stays() {
        let text = |markdown: &str| -> String { plain(markdown).iter().map(|(t, _)| t.clone()).collect() };
        assert_eq!(text("Source: *java_6a5c8bb1*"), "Source: java_6a5c8bb1");
        assert_eq!(text("a * b and *args"), "a * b and *args");
    }

    #[test]
    fn escapes_and_snake_case_stay_readable() {
        let text: String = plain(r"a\_b snake_case `x_y`").iter().map(|(t, _)| t.clone()).collect();
        assert_eq!(text, "a_b snake_case x_y");
    }

    #[test]
    fn images_go_entities_are_read_and_underscores_emphasize_only_outside_words() {
        let text = |markdown: &str| -> String { plain(markdown).iter().map(|(t, _)| t.clone()).collect() };
        assert_eq!(
            text("![Baseline icon](data:image/svg+xml;base64,PHN2Zz4=) _Widely available (Baseline since 2015)_"),
            "Widely available (Baseline since 2015)"
        );
        assert_eq!(text("Syntax: &lt;color&gt; &amp; `&lt;`"), "Syntax: <color> & &lt;");
        assert_eq!(
            text("snake_case __init__ _x_ a_b_c &nope"),
            "snake_case __init__ x a_b_c &nope"
        );
        assert_eq!(text("! [not an image"), "! [not an image");
    }
}
