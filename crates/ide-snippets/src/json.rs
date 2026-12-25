//! JSON with comments and trailing commas, as snippet files are written, made plain in one pass: a file of an installed
//! package may be made to keep a reader busy.

/// `text` as plain JSON: comments and trailing commas become spaces, so the places in error messages still match.
pub(crate) fn plain(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    // Where the last comma stands in `out`, while nothing but spaces and comments came after it.
    let mut comma = None;
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let from = at;
        match (byte, bytes.get(at + 1)) {
            (b'"', _) => {
                at += 1;
                while let Some(&inner) = bytes.get(at) {
                    at += if inner == b'\\' { 2 } else { 1 };
                    if inner == b'"' {
                        break;
                    }
                }
                at = at.min(bytes.len());
                out.extend_from_slice(&bytes[from..at]);
                comma = None;
                continue;
            }
            (b'/', Some(b'/')) => at = text[at..].find('\n').map_or(bytes.len(), |n| at + n),
            (b'/', Some(b'*')) => at = text[at + 2..].find("*/").map_or(bytes.len(), |n| at + n + 4),
            _ => {
                match byte {
                    b',' => comma = Some(out.len()),
                    b'}' | b']' => {
                        if let Some(trailing) = comma.take() {
                            out[trailing] = b' ';
                        }
                    }
                    _ if byte.is_ascii_whitespace() => {}
                    _ => comma = None,
                }
                out.push(byte);
                at += 1;
                continue;
            }
        }
        out.extend(bytes[from..at].iter().map(|&b| if b == b'\n' { b'\n' } else { b' ' }));
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn comments_and_trailing_commas_go_and_strings_keep_theirs() {
        let text = r#"{
            // für "a"
            "a": ["// no", "x\"/*", 1, /* 2, */ ],
            /* two
               lines */ "b": {"c": "ü,}", }, // last
        }"#;
        let value: Value = serde_json::from_str(&plain(text)).unwrap();
        assert_eq!(value, json!({"a": ["// no", "x\"/*", 1], "b": {"c": "ü,}"}}));
        assert_eq!(plain(text).lines().count(), text.lines().count());
    }

    #[test]
    fn broken_input_ends_and_stays_broken() {
        for text in ["\"", "\"\\", "/*", "/", "{,", "[1,,]", "ü,]", "//"] {
            assert!(serde_json::from_str::<Value>(&plain(text)).is_err(), "{text}");
        }
    }

    #[test]
    fn a_long_run_of_commas_takes_one_pass() {
        let text = format!("[{}]", ",".repeat(1_000_000));
        assert_eq!(plain(&text).len(), text.len());
    }
}
