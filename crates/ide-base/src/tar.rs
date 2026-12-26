//! The headers of a tar stream: ustar's names, GNU's long names and large sizes, and pax records. What an entry may be
//! and where it may go is for the reader of the archive to decide; nothing here is trusted.

/// Headers and data are padded to blocks of this many bytes.
pub const BLOCK: usize = 512;

/// The header of one entry, the names of its extended headers applied by [`Names`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    /// The path as the archive wrote it.
    pub name: String,
    /// The target of a symbolic or hard link, else empty.
    pub link: String,
    /// The type flag, such as `b'0'` for a file.
    pub kind: u8,
    pub mode: u64,
    /// The bytes of data that follow, without their padding.
    pub size: u64,
}

/// Why a header cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Damage {
    Checksum,
    /// A numeric field holds something else.
    Number,
}

impl Header {
    pub fn read(block: &[u8; BLOCK]) -> Result<Header, Damage> {
        if !checksum_holds(block)? {
            return Err(Damage::Checksum);
        }
        let own = text(part(block, 0, 100));
        let prefix = if part(block, 257, 262) == b"ustar" {
            text(part(block, 345, 500))
        } else {
            String::new()
        };
        Ok(Header {
            name: if prefix.is_empty() {
                own
            } else {
                format!("{prefix}/{own}")
            },
            link: text(part(block, 157, 257)),
            kind: block[156],
            mode: number(part(block, 100, 108))?,
            size: number(part(block, 124, 136))?,
        })
    }

    /// Whether its data is not an entry but says something about the next ones, for [`Names::extend`].
    pub fn is_extension(&self) -> bool {
        matches!(self.kind, b'x' | b'g' | b'L' | b'K')
    }
}

/// The names extended headers gave the next entry.
#[derive(Debug, Default)]
pub struct Names {
    name: Option<String>,
    link: Option<String>,
}

impl Names {
    /// Takes what `data`, that of the extension `header`, says about the next entry.
    pub fn extend(&mut self, header: &Header, data: &[u8]) {
        match header.kind {
            b'L' => self.name = Some(text(data)),
            b'K' => self.link = Some(text(data)),
            b'x' => {
                for (key, value) in records(data) {
                    match key {
                        "path" => self.name = Some(value.to_owned()),
                        "linkpath" => self.link = Some(value.to_owned()),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    /// `header` with the names given it, which count for no entry after it.
    pub fn apply(&mut self, mut header: Header) -> Header {
        if let Some(name) = self.name.take() {
            header.name = name;
        }
        if let Some(link) = self.link.take() {
            header.link = link;
        }
        header
    }
}

fn part(block: &[u8; BLOCK], start: usize, end: usize) -> &[u8] {
    block.get(start..end).unwrap_or_default()
}

/// A field up to its first NUL; bytes that are no UTF-8 become replacement characters.
fn text(field: &[u8]) -> String {
    let own = field.split(|byte| *byte == 0).next().unwrap_or_default();
    String::from_utf8_lossy(own).into_owned()
}

/// A numeric field: octal digits, or GNU's base-256 with the top bit set.
fn number(field: &[u8]) -> Result<u64, Damage> {
    if let Some((first, rest)) = field.split_first()
        && first & 0x80 != 0
    {
        return rest
            .iter()
            .try_fold(u64::from(first & 0x7f), |value, byte| {
                value.checked_mul(256)?.checked_add(u64::from(*byte))
            })
            .ok_or(Damage::Number);
    }
    let digits = text(field);
    match digits.trim_matches(' ') {
        "" => Ok(0),
        digits => u64::from_str_radix(digits, 8).map_err(|_| Damage::Number),
    }
}

/// Some old writers sum the bytes as signed ones.
fn checksum_holds(block: &[u8; BLOCK]) -> Result<bool, Damage> {
    let stored = number(part(block, 148, 156))?;
    let summed = || {
        let blank = |at: usize| (148..156).contains(&at);
        (block.iter().enumerate()).map(move |(at, byte)| if blank(at) { b' ' } else { *byte })
    };
    let unsigned: u64 = summed().map(u64::from).sum();
    let signed: i64 = summed().map(|byte| i64::from(byte.cast_signed())).sum();
    Ok(stored == unsigned || i64::try_from(stored).is_ok_and(|stored| stored == signed))
}

/// The records `length key=value\n` of a pax header, up to the first that does not add up.
fn records(data: &[u8]) -> Vec<(&str, &str)> {
    let mut found = Vec::new();
    let mut rest = data;
    while let Some(space) = rest.iter().position(|byte| *byte == b' ')
        && let Some(length) = (rest.get(..space))
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| digits.parse::<usize>().ok())
        && let Some(record) = rest.get(space + 1..length)
    {
        let record = record.strip_suffix(b"\n").unwrap_or(record);
        if let Ok(record) = std::str::from_utf8(record)
            && let Some(pair) = record.split_once('=')
        {
            found.push(pair);
        }
        rest = rest.get(length..).unwrap_or_default();
    }
    found
}

/// Archives for tests, the harmful ones too, which the system's tar refuses to make.
#[cfg(any(test, feature = "testing"))]
pub mod testing {
    use super::BLOCK;

    /// The ustar header of an entry with `size` bytes of data.
    pub fn header(name: &str, size: usize, kind: u8, link: &str, mode: u32) -> Vec<u8> {
        let mut header = vec![0u8; BLOCK];
        let mut set = |at: usize, value: &[u8]| {
            for (to, from) in header.iter_mut().skip(at).zip(value) {
                *to = *from;
            }
        };
        set(0, name.as_bytes());
        set(100, format!("{mode:07o}\0").as_bytes());
        set(108, b"0000000\0");
        set(116, b"0000000\0");
        set(124, format!("{size:011o}\0").as_bytes());
        set(136, b"00000000000\0");
        set(148, b"        ");
        set(156, &[kind]);
        set(157, link.as_bytes());
        set(257, b"ustar\x0000");
        let sum: u32 = header.iter().map(|byte| u32::from(*byte)).sum();
        for (to, from) in header.iter_mut().skip(148).zip(format!("{sum:06o}\0 ").bytes()) {
            *to = from;
        }
        header
    }

    /// An entry: its header and its data, padded.
    pub fn entry(name: &str, kind: u8, data: &[u8], link: &str, mode: u32) -> Vec<u8> {
        let mut entry = header(name, data.len(), kind, link, mode);
        entry.extend_from_slice(data);
        entry.resize(entry.len().div_ceil(BLOCK) * BLOCK, 0);
        entry
    }

    pub fn end() -> [u8; 2 * BLOCK] {
        [0; 2 * BLOCK]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(name: &str, kind: u8) -> [u8; BLOCK] {
        testing::header(name, 7, kind, "to", 0o755).try_into().unwrap()
    }

    /// `block` with `value` at `at` and the checksum that then holds.
    fn with(mut block: [u8; BLOCK], at: usize, value: &[u8]) -> [u8; BLOCK] {
        block[at..at + value.len()].copy_from_slice(value);
        block[148..156].fill(b' ');
        let sum: u32 = block.iter().map(|byte| u32::from(*byte)).sum();
        block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        block
    }

    #[test]
    fn a_header_names_its_entry() {
        let header = Header::read(&block("a/b", b'2')).unwrap();
        let expected = Header {
            name: "a/b".into(),
            link: "to".into(),
            kind: b'2',
            mode: 0o755,
            size: 7,
        };
        assert_eq!(header, expected);
        let prefixed = with(block("b", b'0'), 345, b"deep/folder");
        assert_eq!(Header::read(&prefixed).unwrap().name, "deep/folder/b");
    }

    #[test]
    fn a_damaged_header_is_told_from_a_field_that_is_no_number() {
        let mut damaged = block("a", b'0');
        damaged[0] = b'X';
        assert_eq!(Header::read(&damaged), Err(Damage::Checksum));
        assert_eq!(Header::read(&with(block("a", b'0'), 124, b"9z")), Err(Damage::Number));
        let endless = with(block("a", b'0'), 124, &[0xff; 12]);
        assert_eq!(Header::read(&endless), Err(Damage::Number));
    }

    #[test]
    fn a_size_past_the_octal_digits_is_read_in_base_256() {
        let mut size = [0u8; 12];
        size[0] = 0x80;
        size[7] = 2;
        assert_eq!(Header::read(&with(block("a", b'0'), 124, &size)).unwrap().size, 2 << 32);
    }

    #[test]
    fn a_checksum_of_signed_bytes_holds_too() {
        let mut block = block("ü", b'0');
        block[148..156].fill(b' ');
        let sum: i32 = block.iter().map(|byte| i32::from(byte.cast_signed())).sum();
        block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        assert_eq!(Header::read(&block).unwrap().name, "ü");
    }

    #[test]
    fn extended_names_count_for_the_next_entry_only() {
        let mut names = Names::default();
        let header = |kind| Header::read(&block("short", kind)).unwrap();
        names.extend(&header(b'x'), "21 path=ü/long name\n18 linkpath=there\n".as_bytes());
        let named = names.apply(header(b'2'));
        assert_eq!((named.name.as_str(), named.link.as_str()), ("ü/long name", "there"));
        assert_eq!(names.apply(header(b'0')).name, "short");
        names.extend(&header(b'L'), b"long\0");
        names.extend(&header(b'g'), b"9 path=x\n");
        assert_eq!(names.apply(header(b'0')).name, "long");
    }

    #[test]
    fn records_end_where_a_length_does_not_add_up() {
        assert_eq!(records(b"8 a=b=c\n6 d=e\n"), [("a", "b=c"), ("d", "e")]);
        for bad in [&b"0 a=b\n"[..], b"1 a=b\n", b"99 a=b\n", b"x a=b\n", b" ", b""] {
            assert!(records(bad).is_empty(), "{bad:?}");
        }
    }
}
