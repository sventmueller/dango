//! How IMAP writes things (RFC 3501, § 4 and § 5.1.3): the items of an answer, quoted strings and the names of folders.

use std::borrow::Cow;

use base64::Engine;
use base64::alphabet::IMAP_MUTF7;
use base64::engine::general_purpose::{GeneralPurpose, NO_PAD};

/// How deep lists stand in each other at most, and how many items one answer has.
const DEEPEST: usize = 8;
const MOST: usize = 10_000;

const BASE64: GeneralPurpose = GeneralPurpose::new(&IMAP_MUTF7, NO_PAD);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Item<'a> {
    /// A word, a number or `NIL`.
    Atom(&'a [u8]),
    /// A quoted string or a literal.
    Text(Cow<'a, [u8]>),
    List(Vec<Item<'a>>),
}

impl Item<'_> {
    pub(super) fn is(&self, word: &str) -> bool {
        matches!(self, Item::Atom(atom) if atom.eq_ignore_ascii_case(word.as_bytes()))
    }

    pub(super) fn number(&self) -> Option<u32> {
        match self {
            Item::Atom(atom) => std::str::from_utf8(atom).ok()?.parse().ok(),
            _ => None,
        }
    }

    pub(super) fn bytes(&self) -> Option<&[u8]> {
        match self {
            Item::Atom(atom) if !self.is("NIL") => Some(atom),
            Item::Text(text) => Some(text),
            _ => None,
        }
    }
}

/// The size of the literal that begins after `line`; none where it announces none.
pub(super) fn announced(line: &[u8]) -> Option<usize> {
    let line = line.strip_suffix(b"\r\n").or_else(|| line.strip_suffix(b"\n"))?;
    let line = line.strip_suffix(b"}")?;
    let start = line.iter().rposition(|byte| *byte == b'{')?;
    std::str::from_utf8(line.get(start + 1..)?).ok()?.parse().ok()
}

/// The items of one whole answer; none where it breaks the rules.
pub(super) fn items(answer: &[u8]) -> Option<Vec<Item<'_>>> {
    let mut reader = Reader {
        rest: answer,
        left: MOST,
    };
    reader.list(0)
}

struct Reader<'a> {
    rest: &'a [u8],
    left: usize,
}

impl<'a> Reader<'a> {
    /// What stands up to the end of the list at `depth`, or of the answer at 0.
    fn list(&mut self, depth: usize) -> Option<Vec<Item<'a>>> {
        let mut items = Vec::new();
        loop {
            let Some((first, rest)) = self.rest.split_first() else {
                return (depth == 0).then_some(items);
            };
            let item = match first {
                b' ' | b'\r' | b'\n' => {
                    self.rest = rest;
                    continue;
                }
                b')' => {
                    self.rest = rest;
                    return (depth > 0).then_some(items);
                }
                b'(' if depth < DEEPEST => {
                    self.rest = rest;
                    Item::List(self.list(depth + 1)?)
                }
                b'(' => return None,
                b'"' => {
                    self.rest = rest;
                    Item::Text(Cow::Owned(self.quoted()?))
                }
                b'{' => Item::Text(Cow::Borrowed(self.literal()?)),
                _ => Item::Atom(self.atom()?),
            };
            self.left = self.left.checked_sub(1)?;
            items.push(item);
        }
    }

    fn quoted(&mut self) -> Option<Vec<u8>> {
        let mut text = Vec::new();
        loop {
            let (first, rest) = self.rest.split_first()?;
            self.rest = rest;
            match first {
                b'"' => return Some(text),
                b'\\' => {
                    let (escaped, rest) = self.rest.split_first()?;
                    self.rest = rest;
                    text.push(*escaped);
                }
                b'\r' | b'\n' => return None,
                byte => text.push(*byte),
            }
        }
    }

    fn literal(&mut self) -> Option<&'a [u8]> {
        let end = self.rest.iter().position(|byte| *byte == b'\n')?;
        let (line, rest) = self.rest.split_at_checked(end + 1)?;
        let (text, rest) = rest.split_at_checked(announced(line)?)?;
        self.rest = rest;
        Some(text)
    }

    /// A word, whose part in brackets may hold what else would end it, as in `BODY[HEADER.FIELDS (FROM)]`.
    fn atom(&mut self) -> Option<&'a [u8]> {
        let mut in_brackets = false;
        let ends = |byte: &u8| {
            match byte {
                b'[' => in_brackets = true,
                b']' => in_brackets = false,
                _ => {}
            }
            matches!(byte, b'\r' | b'\n') || (!in_brackets && matches!(byte, b' ' | b'(' | b')' | b'"'))
        };
        let end = self.rest.iter().position(ends).unwrap_or(self.rest.len());
        let (atom, rest) = self.rest.split_at_checked(end)?;
        self.rest = rest;
        (!atom.is_empty()).then_some(atom)
    }
}

/// `text` in quotes; none for one that only a literal can hold.
pub(super) fn quoted(text: &str) -> Option<String> {
    let is_plain = |letter: char| letter == ' ' || letter.is_ascii_graphic();
    (text.chars().all(is_plain)).then(|| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")))
}

/// The name of a folder as the server writes it, in the UTF-7 of IMAP.
pub(super) fn folder_name(name: &str) -> String {
    let mut written = String::new();
    let mut other = Vec::new();
    let end = |other: &mut Vec<u8>, written: &mut String| {
        if !other.is_empty() {
            written.push('&');
            BASE64.encode_string(&*other, written);
            written.push('-');
            other.clear();
        }
    };
    for letter in name.chars() {
        if letter == ' ' || letter.is_ascii_graphic() {
            end(&mut other, &mut written);
            written.push(letter);
            if letter == '&' {
                written.push('-');
            }
        } else {
            let mut units = [0; 2];
            other.extend(
                letter
                    .encode_utf16(&mut units)
                    .iter()
                    .flat_map(|unit| unit.to_be_bytes()),
            );
        }
    }
    end(&mut other, &mut written);
    written
}

/// The name of a folder as people read it; `written` itself where it is not in the UTF-7 of IMAP.
pub(super) fn read_folder_name(written: &str) -> String {
    decoded(written).unwrap_or_else(|| written.to_owned())
}

fn decoded(written: &str) -> Option<String> {
    let (mut name, mut rest) = (String::new(), written);
    while let Some((before, after)) = rest.split_once('&') {
        name.push_str(before);
        let (code, after) = after.split_once('-')?;
        if code.is_empty() {
            name.push('&');
        } else {
            let bytes = BASE64.decode(code).ok()?;
            let (units, odd) = bytes.as_chunks::<2>();
            let units: Vec<u16> = units.iter().map(|unit| u16::from_be_bytes(*unit)).collect();
            name.push_str(&String::from_utf16(&units).ok().filter(|_| odd.is_empty())?);
        }
        rest = after;
    }
    name.push_str(rest);
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_read_with_its_literals_quotes_and_brackets() {
        let answer = b"* 3 FETCH (UID 7 BODY[HEADER.FIELDS (FROM)]<0> {5}\r\na)\r\nb X \"q\\\"(\" NIL)\r\n";
        let read = items(answer).unwrap();
        assert!(read[2].is("fetch"));
        let Item::List(inner) = &read[3] else {
            panic!("{read:?}");
        };
        assert_eq!(inner[1].number(), Some(7));
        assert_eq!(inner[2], Item::Atom(b"BODY[HEADER.FIELDS (FROM)]<0>"));
        assert_eq!(inner[3], Item::Text(Cow::Borrowed(b"a)\r\nb")));
        assert_eq!(inner[5], Item::Text(Cow::Borrowed(b"q\"(")));
        assert_eq!(inner[6].bytes(), None);
    }

    #[test]
    fn a_broken_answer_is_refused_and_a_deep_one_too() {
        for broken in [
            "(",
            ")",
            "\"open",
            "{9}\r\nshort",
            "{x}\r\n",
            "{99999999999999999999}\r\n",
            "((((((((((",
        ] {
            assert_eq!(items(broken.as_bytes()), None, "{broken}");
        }
        assert_eq!(items(&b"a ".repeat(MOST + 1)), None);
        assert_eq!(announced(b"x {12}\r\n"), Some(12));
        assert_eq!(announced(b"x {-1}\r\n"), None);
    }

    #[test]
    fn folders_keep_their_names_there_and_back() {
        assert_eq!(folder_name("Entwürfe & mehr"), "Entw&APw-rfe &- mehr");
        for name in ["INBOX", "Entwürfe", "日本語/&", "😀"] {
            assert_eq!(read_folder_name(&folder_name(name)), name);
        }
        for odd in ["&", "&!-", "&AA-", "&2D0-"] {
            assert_eq!(read_folder_name(odd), odd);
        }
    }

    #[test]
    fn what_could_end_a_command_is_never_quoted() {
        assert_eq!(quoted("a\"b\\").as_deref(), Some("\"a\\\"b\\\\\""));
        for text in ["a\r\nb", "a\nb", "ä", "\0"] {
            assert_eq!(quoted(text), None);
        }
    }
}
