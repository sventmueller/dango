//! Words from a package or the gallery, made fit to be shown.

/// The most characters of a text that are kept.
const LONGEST: usize = 500;

/// `text` on one line without control characters and marks that turn the direction of what follows, cut where it is
/// too long.
pub(crate) fn clean(text: &str) -> String {
    let turns = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let one_line: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|&c| !c.is_control() && !turns(c))
        .take(LONGEST)
        .collect();
    one_line.trim().to_string()
}

/// The name in an entry of a package's authors, without the mail address behind it.
pub(crate) fn author(entry: &str) -> String {
    let name = match entry.split_once('<') {
        Some((name, _)) if !name.trim().is_empty() => name,
        _ => entry.trim_matches(['<', '>']),
    };
    clean(name)
}

/// The project's web address, if it is one a browser may open.
pub(crate) fn link(address: &str) -> Option<String> {
    let address = address.trim();
    let safe = address.starts_with("https://")
        && address.len() <= LONGEST
        && !address.contains(|c: char| c.is_whitespace() || c.is_control());
    safe.then(|| address.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shown_words_are_one_line_and_cannot_turn_the_text_around_them() {
        assert_eq!(clean(" a\nb\u{202e}c\u{7} "), "a bc");
        assert_eq!(clean(&"x".repeat(900)).len(), LONGEST);
    }

    #[test]
    fn an_author_goes_by_name() {
        assert_eq!(author("Ada Example <ada@example.com>"), "Ada Example");
        assert_eq!(author("<ada@example.com>"), "ada@example.com");
        assert_eq!(author("ada"), "ada");
    }

    #[test]
    fn only_a_web_address_is_a_link() {
        assert!(link("https://example.com/x").is_some());
        for bad in [
            "http://example.com",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://a b",
        ] {
            assert_eq!(link(bad), None, "{bad}");
        }
    }
}
