//! Percent encoding as forms and queries use it.

use std::fmt::Write;

/// `value` with everything but the unreserved characters of RFC 3986 percent-encoded.
pub fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// A percent-encoded query value as text.
pub fn decode(value: &str) -> String {
    let mut out = Vec::with_capacity(value.len());
    let mut rest = value.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        rest = after;
        let escaped = (after.get(..2).filter(|_| *first == b'%'))
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (escaped, first) {
            (Some(byte), _) => {
                out.push(byte);
                rest = after.get(2..).unwrap_or_default();
            }
            (None, b'+') => out.push(b' '),
            (None, byte) => out.push(*byte),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `fields` as a form's body or a query.
pub fn form(fields: &[(&str, &str)]) -> String {
    (fields.iter())
        .map(|(name, value)| format!("{}={}", encode(name), encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// The value of `name` in `query`.
pub fn query(query: &str, name: &str) -> Option<String> {
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
        .map(decode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_survives_the_way_there_and_back() {
        for value in ["a b+c", "ä/ö?&=%", "100%", ""] {
            assert_eq!(decode(&encode(value)), value);
        }
        assert_eq!(decode("a%2Fb+c%3"), "a/b c%3");
        assert_eq!(form(&[("a", "1 2"), ("b", "&")]), "a=1%202&b=%26");
        assert_eq!(query("code=c%20d&state=s", "code").as_deref(), Some("c d"));
        assert_eq!(query("barcode=1", "code"), None);
    }
}
