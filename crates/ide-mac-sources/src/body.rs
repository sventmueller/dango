//! The text iMessage keeps only as `attributedBody`: a styled text in the archive format of NeXTSTEP, which Apple does
//! not describe. Whatever is not laid out exactly as known gives no text rather than a wrong one.

const HEADER: &[u8] = b"\x04\x0bstreamtyped";
const CLASS: &[u8] = b"NSString";
/// Introduces the bytes of a string.
const BYTES: &[u8] = &[0x84, 0x01, b'+'];

/// The text `archive` holds.
pub(crate) fn text(archive: &[u8]) -> Option<String> {
    let rest = archive.strip_prefix(HEADER)?;
    // The styled text's own string is the first in the archive; its class name appears once, before it.
    let class = rest.windows(CLASS.len()).position(|window| window == CLASS)?;
    // The class's version, which has been 1 ever since, then whether it is the string or its superclass that begins.
    let rest = rest.get(class + CLASS.len()..)?.strip_prefix(&[0x01])?;
    let rest = rest.strip_prefix(&[0x94]).or_else(|| rest.strip_prefix(&[0x95]))?;
    let (length, rest) = length(rest.strip_prefix(BYTES)?)?;
    String::from_utf8(rest.get(..length)?.to_vec()).ok()
}

fn length(bytes: &[u8]) -> Option<(usize, &[u8])> {
    let (&first, rest) = bytes.split_first()?;
    match first {
        0x81 => {
            let (length, rest) = rest.split_first_chunk::<2>()?;
            Some((usize::from(u16::from_le_bytes(*length)), rest))
        }
        0x82 => {
            let (length, rest) = rest.split_first_chunk::<4>()?;
            Some((usize::try_from(u32::from_le_bytes(*length)).ok()?, rest))
        }
        small @ 0..=0x7f => Some((usize::from(small), rest)),
        _ => None,
    }
}

/// An archive of `text` as Messages writes it, for artificial messages.
#[cfg(any(feature = "testing", test))]
pub(crate) fn archive(text: &str) -> Vec<u8> {
    let mut archive = HEADER.to_vec();
    archive
        .extend(b"\x81\xe8\x03\x84\x01\x40\x84\x84\x84\x12NSAttributedString\x00\x84\x84\x08NSObject\x00\x85\x92\x84");
    archive.extend(b"\x84\x84\x08NSString\x01\x94\x84\x01+");
    match u16::try_from(text.len()) {
        Ok(short @ 0..0x80) => archive.push(u8::try_from(short).unwrap_or_default()),
        Ok(length) => {
            archive.push(0x81);
            archive.extend(length.to_le_bytes());
        }
        Err(_) => {
            archive.push(0x82);
            archive.extend(u32::try_from(text.len()).unwrap_or(u32::MAX).to_le_bytes());
        }
    }
    archive.extend(text.as_bytes());
    archive.extend(b"\x86\x84\x02iI\x01\x0a\x92\x84\x84\x84\x0cNSDictionary\x00\x94\x84\x01i\x00\x86\x86");
    archive
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(hex.get(at..at + 2).unwrap(), 16).unwrap())
            .collect()
    }

    /// Written by `NSArchiver` of macOS 27.
    const HALLO: &str = "040b73747265616d747970656481e803840140848484124e5341747472696275746564537472696e67008484084e534f626a656374008592848484084e53537472696e67019484012b0a48616c6c6f20416e6e618684026949010a928484840c4e5344696374696f6e6172790094840169008686";
    const GRUESSE: &str = "040b73747265616d747970656481e803840140848484194e534d757461626c6541747472696275746564537472696e67008484124e5341747472696275746564537472696e67008484084e534f626a6563740085928484840f4e534d757461626c65537472696e67018484084e53537472696e67019584012b0c4772c3bcc39f6520f09f918b8684";

    #[test]
    fn what_macos_archives_reads_as_its_text() {
        assert_eq!(text(&bytes(HALLO)).as_deref(), Some("Hallo Anna"));
        assert_eq!(text(&bytes(GRUESSE)).as_deref(), Some("Grüße 👋"));
        assert_eq!(archive("Hallo Anna"), bytes(HALLO));
    }

    #[test]
    fn texts_of_every_length_come_back() {
        for length in [0, 1, 127, 128, 300, 65_535, 65_536, 70_000] {
            let long = "a".repeat(length);
            assert_eq!(text(&archive(&long)).as_deref(), Some(long.as_str()), "{length}");
        }
    }

    #[test]
    fn a_damaged_or_unknown_archive_gives_no_text() {
        let whole = archive("Hallo Anna");
        let read = whole.windows(10).position(|window| window == b"Hallo Anna").unwrap() + 10;
        for end in 0..read {
            assert_eq!(text(whole.get(..end).unwrap()), None, "{end}");
        }
        assert_eq!(text(b""), None);
        assert_eq!(text(b"bplist00 NSString\x01\x94\x84\x01+\x01a"), None);
        let mut other = whole.clone();
        let version = other.windows(9).position(|window| window == b"NSString\x01").unwrap() + 8;
        *other.get_mut(version).unwrap() = 2;
        assert_eq!(text(&other), None);
    }
}
