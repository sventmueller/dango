//! Encodings the user names for a file that is neither UTF-8 nor UTF-16 with a byte order mark (E346): Dango never
//! guesses one, but reads and writes the file in the one the user chose.

use std::borrow::Cow;

/// An encoding the user can choose for a file, beside the UTF-8 and UTF-16 with a byte order mark that open by
/// themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Charset {
    Windows1252,
    Latin1,
    Latin9,
    MacRoman,
    ShiftJis,
    EucJp,
    Gbk,
    Big5,
    EucKr,
    Koi8R,
    /// UTF-16, little-endian, without a byte order mark.
    Utf16Le,
    /// UTF-16, big-endian, without a byte order mark.
    Utf16Be,
}

/// A character the chosen encoding cannot write, which refuses the save instead of being replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unmappable {
    pub character: char,
    pub charset: Charset,
}

impl Charset {
    /// Every encoding the user can choose, in the order the menu offers them.
    pub const ALL: [Charset; 12] = [
        Charset::Windows1252,
        Charset::Latin1,
        Charset::Latin9,
        Charset::MacRoman,
        Charset::ShiftJis,
        Charset::EucJp,
        Charset::Gbk,
        Charset::Big5,
        Charset::EucKr,
        Charset::Koi8R,
        Charset::Utf16Le,
        Charset::Utf16Be,
    ];

    /// The name the choice is stored under, which never changes.
    pub fn name(self) -> &'static str {
        match self {
            Charset::Windows1252 => "windows-1252",
            Charset::Latin1 => "iso-8859-1",
            Charset::Latin9 => "iso-8859-15",
            Charset::MacRoman => "macintosh",
            Charset::ShiftJis => "shift_jis",
            Charset::EucJp => "euc-jp",
            Charset::Gbk => "gbk",
            Charset::Big5 => "big5",
            Charset::EucKr => "euc-kr",
            Charset::Koi8R => "koi8-r",
            Charset::Utf16Le => "utf-16le-nobom",
            Charset::Utf16Be => "utf-16be-nobom",
        }
    }

    /// The encoding stored as `name`.
    pub fn named(name: &str) -> Option<Charset> {
        Charset::ALL.into_iter().find(|charset| charset.name() == name)
    }

    /// The encoding's usual name, the same in every language.
    pub fn label(self) -> &'static str {
        match self {
            Charset::Windows1252 => "Windows-1252",
            Charset::Latin1 => "ISO-8859-1",
            Charset::Latin9 => "ISO-8859-15",
            Charset::MacRoman => "MacRoman",
            Charset::ShiftJis => "Shift-JIS",
            Charset::EucJp => "EUC-JP",
            Charset::Gbk => "GBK",
            Charset::Big5 => "Big5",
            Charset::EucKr => "EUC-KR",
            Charset::Koi8R => "KOI8-R",
            Charset::Utf16Le => "UTF-16 LE",
            Charset::Utf16Be => "UTF-16 BE",
        }
    }

    /// The encoding of `encoding_rs`; `None` for ISO-8859-1, which the Encoding Standard reads as Windows-1252.
    fn standard(self) -> Option<&'static encoding_rs::Encoding> {
        Some(match self {
            Charset::Latin1 => return None,
            Charset::Windows1252 => encoding_rs::WINDOWS_1252,
            Charset::Latin9 => encoding_rs::ISO_8859_15,
            Charset::MacRoman => encoding_rs::MACINTOSH,
            Charset::ShiftJis => encoding_rs::SHIFT_JIS,
            Charset::EucJp => encoding_rs::EUC_JP,
            Charset::Gbk => encoding_rs::GBK,
            Charset::Big5 => encoding_rs::BIG5,
            Charset::EucKr => encoding_rs::EUC_KR,
            Charset::Koi8R => encoding_rs::KOI8_R,
            Charset::Utf16Le => encoding_rs::UTF_16LE,
            Charset::Utf16Be => encoding_rs::UTF_16BE,
        })
    }

    /// The text `bytes` hold in this encoding; `None` where they are no valid text in it or the text would not be
    /// written back as the same bytes, as legacy encodings that map several byte sequences to one character do.
    pub(crate) fn decode(self, bytes: &[u8]) -> Option<String> {
        let text = self.decode_raw(bytes)?;
        (self.encode_raw(&text).ok()? == bytes).then_some(text)
    }

    fn decode_raw(self, bytes: &[u8]) -> Option<String> {
        match self.standard() {
            None => Some(bytes.iter().map(|&byte| char::from(byte)).collect()),
            Some(standard) => standard
                .decode_without_bom_handling_and_without_replacement(bytes)
                .map(Cow::into_owned),
        }
    }

    /// The bytes of `text` in this encoding, or the first character it cannot write so that it reads back the same.
    pub(crate) fn encode(self, text: &str) -> Result<Vec<u8>, Unmappable> {
        let bytes = self.encode_raw(text)?;
        if self.decode_raw(&bytes).as_deref() == Some(text) {
            return Ok(bytes);
        }
        let comes_back = |c: char| {
            let mut buffer = [0; 4];
            let one = c.encode_utf8(&mut buffer);
            self.encode_raw(one)
                .ok()
                .and_then(|written| self.decode_raw(&written))
                .as_deref()
                == Some(one)
        };
        Err(Unmappable {
            character: text
                .chars()
                .find(|c| !comes_back(*c))
                .unwrap_or(char::REPLACEMENT_CHARACTER),
            charset: self,
        })
    }

    fn encode_raw(self, text: &str) -> Result<Vec<u8>, Unmappable> {
        let unmappable = |character| Unmappable {
            character,
            charset: self,
        };
        match self {
            Charset::Latin1 => text
                .chars()
                .map(|c| u8::try_from(u32::from(c)).map_err(|_| unmappable(c)))
                .collect(),
            // The Encoding Standard writes UTF-16 as UTF-8, so its units are made here.
            Charset::Utf16Le => Ok(text.encode_utf16().flat_map(u16::to_le_bytes).collect()),
            Charset::Utf16Be => Ok(text.encode_utf16().flat_map(u16::to_be_bytes).collect()),
            _ => {
                let standard = self.standard().unwrap_or(encoding_rs::WINDOWS_1252);
                let mut encoder = standard.new_encoder();
                let room = encoder
                    .max_buffer_length_from_utf8_without_replacement(text.len())
                    .unwrap_or(text.len().saturating_mul(4));
                let mut out = Vec::with_capacity(room);
                match encoder.encode_from_utf8_to_vec_without_replacement(text, &mut out, true) {
                    (encoding_rs::EncoderResult::Unmappable(c), _) => Err(unmappable(c)),
                    _ => Ok(out),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_finds_its_encoding_again() {
        for charset in Charset::ALL {
            assert_eq!(Charset::named(charset.name()), Some(charset));
        }
        assert_eq!(Charset::named("utf-8"), None);
    }

    #[test]
    fn latin1_bytes_round_trip_unchanged() {
        let bytes: Vec<u8> = (0..=255).collect();
        let text = Charset::Latin1.decode(&bytes).unwrap();
        assert_eq!(text.chars().nth(0xFC), Some('ü'));
        assert_eq!(Charset::Latin1.encode(&text).unwrap(), bytes);
        let file = b"Gr\xFC\xDFe aus K\xF6ln\r\n";
        let text = Charset::Latin1.decode(file).unwrap();
        assert_eq!(text, "Grüße aus Köln\r\n");
        assert_eq!(Charset::Latin1.encode(&text).unwrap(), file);
    }

    #[test]
    fn shift_jis_bytes_round_trip_unchanged() {
        let file = b"\x82\xb1\x82\xf1\x82\xc9\x82\xbf\x82\xcd\x90\xa2\x8a\x45\n";
        let text = Charset::ShiftJis.decode(file).unwrap();
        assert_eq!(text, "こんにちは世界\n");
        assert_eq!(Charset::ShiftJis.encode(&text).unwrap(), file);
    }

    #[test]
    fn a_character_the_encoding_lacks_is_named_instead_of_replaced() {
        assert_eq!(
            Charset::Latin1.encode("a€b"),
            Err(Unmappable {
                character: '€',
                charset: Charset::Latin1
            })
        );
        assert_eq!(Charset::Windows1252.encode("€").unwrap(), b"\x80");
        assert_eq!(Charset::ShiftJis.encode("ü").map_err(|e| e.character), Err('ü'));
    }

    #[test]
    fn bytes_that_would_not_be_written_back_the_same_are_no_text_in_the_encoding() {
        assert_eq!(
            Charset::ShiftJis.decode(b"\x81\xe0").as_deref(),
            Some("\u{2252}"),
            "the row the encoder writes"
        );
        assert_eq!(
            Charset::ShiftJis.decode(b"\x87\x90"),
            None,
            "a second byte sequence for the same character"
        );
        assert_eq!(Charset::Latin1.decode(b"\xff").as_deref(), Some("\u{ff}"));
    }

    #[test]
    fn utf16_without_a_mark_reads_and_writes_its_units() {
        let file = b"a\0\xFC\0\n\0";
        let text = Charset::Utf16Le.decode(file).unwrap();
        assert_eq!(text, "aü\n");
        assert_eq!(Charset::Utf16Le.encode(&text).unwrap(), file);
        assert_eq!(Charset::Utf16Be.encode("a").unwrap(), b"\0a");
        assert_eq!(Charset::Utf16Le.decode(b"a\0b"), None, "half a unit is no text");
    }

    #[test]
    fn bytes_that_are_no_text_in_the_encoding_are_refused() {
        assert_eq!(Charset::ShiftJis.decode(b"\x82"), None);
        assert!(
            Charset::Windows1252.decode(b"\x81\x8D").is_some(),
            "every byte is a character"
        );
    }
}
