//! Texts as JSON, for the scripts of a page.

use std::fmt::Write;

/// `text` as a JSON string, which a script may hold as it is.
pub(super) fn quoted(text: &str) -> String {
    let mut told = String::with_capacity(text.len() + 2);
    told.push('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => told.extend(['\\', c]),
            c if c.is_control() || matches!(c, '<' | '\u{2028}' | '\u{2029}') => {
                // Writing to a string cannot fail.
                let _ = write!(told, "\\u{:04x}", u32::from(c));
            }
            c => told.push(c),
        }
    }
    told.push('"');
    told
}

/// A JSON list of `entries`, each JSON already.
pub(super) fn list(entries: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", entries.into_iter().collect::<Vec<_>>().join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_stays_one_string_whatever_it_holds() {
        assert_eq!(quoted("a\"b\\c\n</script>"), r#""a\"b\\c\u000a\u003c/script>""#);
        assert_eq!(quoted("ä\u{2028}"), "\"ä\\u2028\"");
        assert_eq!(list([quoted("a"), quoted("b")]), r#"["a","b"]"#);
        assert_eq!(list([]), "[]");
    }
}
