//! The line comments of a Rust file, which its syntax tree leaves out or, for doc comments, keeps without their form.

/// A line comment from its `//` to the end of the line, behind code or alone.
#[derive(Debug, PartialEq)]
pub(crate) struct Comment<'t> {
    pub(crate) line: usize,
    /// `///` for an item's documentation, `//!` for a module's, else `//`.
    pub(crate) marker: &'static str,
    /// What follows the marker.
    pub(crate) text: &'t str,
}

/// The line comments of the Rust source `text`; what looks like one inside a literal or a block comment is none.
pub(crate) fn line_comments(text: &str) -> Vec<Comment<'_>> {
    let bytes = text.as_bytes();
    let mut comments = Vec::new();
    let (mut at, mut line) = (0, 1);
    while at < bytes.len() {
        let rest = &bytes[at..];
        let length = match rest {
            [b'/', b'/', ..] => {
                let end = position(rest, |byte| byte == b'\n');
                comments.push(comment(line, &text[at..at + end]));
                end
            }
            [b'/', b'*', ..] => block(rest),
            [b'"', ..] => 1 + quoted(&rest[1..], b'"'),
            [b'\'', ..] => character(rest),
            [first, ..] if is_word(*first) => {
                let word = position(rest, |byte| !is_word(byte));
                match &rest[..word] {
                    b"r" | b"br" | b"cr" => word + raw(&rest[word..]),
                    _ => word,
                }
            }
            _ => 1,
        };
        line += rest[..length.min(rest.len())]
            .iter()
            .filter(|byte| **byte == b'\n')
            .count();
        at += length;
    }
    comments
}

fn comment(line: usize, text: &str) -> Comment<'_> {
    let marker = if text.starts_with("//!") {
        "//!"
    } else if text.starts_with("///") && !text.starts_with("////") {
        "///"
    } else {
        "//"
    };
    Comment {
        line,
        marker,
        text: &text[marker.len()..],
    }
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || !byte.is_ascii()
}

/// Where the first byte of `bytes` that is `wanted` stands, or their end.
fn position(bytes: &[u8], wanted: impl Fn(u8) -> bool) -> usize {
    bytes.iter().position(|&byte| wanted(byte)).unwrap_or(bytes.len())
}

/// The length of a literal's `inside` up to and with its closing `quote`.
fn quoted(inside: &[u8], quote: u8) -> usize {
    let mut at = 0;
    while at < inside.len() {
        match inside[at] {
            b'\\' => at += 2,
            byte if byte == quote => return at + 1,
            _ => at += 1,
        }
    }
    inside.len()
}

/// The length of the block comment `rest` starts with, those nested in it included.
fn block(rest: &[u8]) -> usize {
    let (mut at, mut depth) = (0, 0);
    while at < rest.len() {
        match &rest[at..] {
            [b'/', b'*', ..] => (at, depth) = (at + 2, depth + 1),
            [b'*', b'/', ..] if depth == 1 => return at + 2,
            [b'*', b'/', ..] => (at, depth) = (at + 2, depth - 1),
            _ => at += 1,
        }
    }
    rest.len()
}

/// The length of the character `rest` starts with, or of the `'` alone where it begins a lifetime.
fn character(rest: &[u8]) -> usize {
    if rest.get(1) == Some(&b'\\') {
        return 1 + quoted(&rest[1..], b'\'');
    }
    let bytes = position(rest.get(2..).unwrap_or_default(), |byte| byte & 0xC0 != 0x80);
    if rest.get(2 + bytes) == Some(&b'\'') {
        3 + bytes
    } else {
        1
    }
}

/// The length of the raw string whose hashes and quote `rest` starts with, 0 if it does not, as after `r#name`.
fn raw(rest: &[u8]) -> usize {
    let hashes = position(rest, |byte| byte != b'#');
    if rest.get(hashes) != Some(&b'"') {
        return 0;
    }
    let mut end = vec![b'"'];
    end.resize(hashes + 1, b'#');
    let inside = &rest[hashes + 1..];
    let length = inside.windows(end.len()).position(|window| window == end);
    length.map_or(rest.len(), |length| hashes + 1 + length + end.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<(usize, &'static str, &str)> {
        let comments = line_comments(text);
        comments.iter().map(|c| (c.line, c.marker, c.text)).collect()
    }

    #[test]
    fn each_form_is_found_behind_code_too() {
        let text = "//! module\n/// item ä\nfn f() {} // after\n//// ruler\n//\n";
        assert_eq!(
            found(text),
            [
                (1, "//!", " module"),
                (2, "///", " item ä"),
                (3, "//", " after"),
                (4, "//", "// ruler"),
                (5, "//", ""),
            ]
        );
    }

    #[test]
    fn literals_and_block_comments_hold_no_line_comments() {
        let text = "let a = \"http://x \\\" // no\n// no\"; // 2\nlet b = r#\"\n// no \" no\n\"#; // 5\nlet c = ['\"', '\\'', '/', 'ä', '\\u{2f}']; // 6\n\
                    fn d<'a>(x: &'a str) {} // 7\n/* // no /* no */\n// no */ // 9\nlet e = (br\"//\", b\"//\", b'/', r#type); // 10\n\
                    let f = for_r\"\"; // 11\n";
        let lines: Vec<(usize, &str)> = line_comments(text).iter().map(|c| (c.line, c.text)).collect();
        assert_eq!(
            lines,
            [
                (2, " 2"),
                (5, " 5"),
                (6, " 6"),
                (7, " 7"),
                (9, " 9"),
                (10, " 10"),
                (11, " 11")
            ]
        );
    }
}
