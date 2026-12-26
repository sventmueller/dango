//! Standard base64, as the escape sequences of a terminal carry it.

/// The bytes of standard base64 `text`, with or without its padding; white space in it is passed over.
pub fn base64(text: &[u8]) -> Option<Vec<u8>> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let mut buffer = 0u32;
    let mut bits = 0;
    for &c in text.iter().filter(|&&c| c != b'=' && !c.is_ascii_whitespace()) {
        buffer = (buffer << 6) | u32::from(value(c)?);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((buffer >> bits) & 0xff).unwrap_or(0));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_reads_with_and_without_padding() {
        assert_eq!(super::base64(b"aGVsbG8="), Some(b"hello".to_vec()));
        assert_eq!(super::base64(b"aGk"), Some(b"hi".to_vec()));
        assert_eq!(super::base64(b"!!"), None);
    }
}
