//! Text that grows at its end, such as streamed output or an answer still arriving. Copies share what it holds, so
//! copying a thread or an entry costs a few pointers per text, and adding to it copies what was added and, now and
//! then, pieces it joins; reading it whole joins it once per copy.

use std::fmt;
use std::ops::Deref;
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};

#[derive(Clone)]
struct Piece {
    text: Arc<str>,
    /// Where the text starts in it, after the start was let go of.
    start: usize,
}

impl Piece {
    fn new(text: Arc<str>) -> Piece {
        Piece { text, start: 0 }
    }

    fn as_str(&self) -> &str {
        &self.text[self.start..]
    }

    fn len(&self) -> usize {
        self.text.len() - self.start
    }
}

/// Text that grows at its end, shared between copies.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(into = "String", from = "String")]
pub struct Text {
    /// In order; a piece is joined with the one before while that one is less than twice as long, so a text has a
    /// few dozen at most.
    pieces: Vec<Piece>,
    len: usize,
    /// The pieces joined, once the text was read whole.
    joined: OnceLock<Arc<str>>,
}

impl Text {
    pub fn new() -> Text {
        Text::default()
    }

    /// Its length in bytes.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn push(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(joined) = self.joined.take()
            && self.pieces.len() > 1
        {
            self.pieces = vec![Piece::new(joined)];
        }
        self.pieces.push(Piece::new(Arc::from(text)));
        self.len += text.len();
        while let [.., before, last] = self.pieces.as_slice()
            && before.len() < 2 * last.len()
        {
            let mut both = String::with_capacity(before.len() + last.len());
            both.push_str(before.as_str());
            both.push_str(last.as_str());
            self.pieces.truncate(self.pieces.len() - 2);
            self.pieces.push(Piece::new(Arc::from(both)));
        }
    }

    /// Lets go of its start so it keeps at most its last `bytes` bytes, where a character begins; whether it let go
    /// of any.
    pub fn keep_last(&mut self, bytes: usize) -> bool {
        if self.len <= bytes {
            return false;
        }
        let mut cut = self.len - bytes;
        let whole = self.pieces.iter().take_while(|piece| {
            let gone = piece.len() <= cut;
            if gone {
                cut -= piece.len();
            }
            gone
        });
        let whole = whole.count();
        self.pieces.drain(..whole);
        if cut > 0
            && let Some(first) = self.pieces.first_mut()
        {
            let text = first.as_str();
            let mut at = cut;
            while !text.is_char_boundary(at) {
                at += 1;
            }
            first.start += at;
            if first.len() == 0 {
                self.pieces.remove(0);
            }
        }
        self.len = self.pieces.iter().map(Piece::len).sum();
        self.joined = OnceLock::new();
        true
    }

    /// What comes after `start`, where the text begins with it.
    pub fn after(&self, start: &Text) -> Option<String> {
        let added = self.len.checked_sub(start.len)?;
        let mut pieces = self.pieces.iter().map(Piece::as_str);
        let mut here = "";
        for piece in &start.pieces {
            let mut there = piece.as_str();
            while !there.is_empty() {
                if here.is_empty() {
                    here = pieces.next()?;
                }
                let both = here.len().min(there.len());
                let shared = std::ptr::eq(here.as_ptr(), there.as_ptr());
                if !shared && here.as_bytes()[..both] != there.as_bytes()[..both] {
                    return None;
                }
                (here, there) = (here.get(both..)?, there.get(both..)?);
            }
        }
        let mut after = String::with_capacity(added);
        after.push_str(here);
        after.extend(pieces);
        Some(after)
    }

    /// The text as one `str`.
    pub fn as_str(&self) -> &str {
        self
    }

    pub fn into_string(self) -> String {
        (*self).to_string()
    }

    /// How many pieces it is made of, which a copy shares.
    pub fn pieces(&self) -> usize {
        self.pieces.len()
    }
}

impl Deref for Text {
    type Target = str;

    fn deref(&self) -> &str {
        match self.pieces.as_slice() {
            [] => "",
            [only] => only.as_str(),
            pieces => self.joined.get_or_init(|| {
                let mut joined = String::with_capacity(self.len);
                for piece in pieces {
                    joined.push_str(piece.as_str());
                }
                Arc::from(joined)
            }),
        }
    }
}

impl AsRef<str> for Text {
    fn as_ref(&self) -> &str {
        self
    }
}

impl From<String> for Text {
    fn from(text: String) -> Text {
        Text::from(text.as_str())
    }
}

impl From<&str> for Text {
    fn from(text: &str) -> Text {
        let mut out = Text::new();
        out.push(text);
        out
    }
}

impl From<&String> for Text {
    fn from(text: &String) -> Text {
        Text::from(text.as_str())
    }
}

impl From<Text> for String {
    fn from(text: Text) -> String {
        text.into_string()
    }
}

impl PartialEq for Text {
    fn eq(&self, other: &Text) -> bool {
        let shared = self.pieces.len() == other.pieces.len()
            && self
                .pieces
                .iter()
                .zip(&other.pieces)
                .all(|(a, b)| Arc::ptr_eq(&a.text, &b.text) && a.start == b.start);
        self.len == other.len && (shared || **self == **other)
    }
}

impl Eq for Text {}

impl PartialEq<str> for Text {
    fn eq(&self, other: &str) -> bool {
        self.len == other.len() && &**self == other
    }
}

impl PartialEq<&str> for Text {
    fn eq(&self, other: &&str) -> bool {
        *self == **other
    }
}

impl PartialEq<String> for Text {
    fn eq(&self, other: &String) -> bool {
        *self == **other
    }
}

impl PartialEq<Text> for str {
    fn eq(&self, other: &Text) -> bool {
        *other == *self
    }
}

impl PartialEq<Text> for &str {
    fn eq(&self, other: &Text) -> bool {
        *other == **self
    }
}

impl PartialEq<Text> for String {
    fn eq(&self, other: &Text) -> bool {
        *other == **self
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&**self, f)
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_built_from_many_small_pieces_reads_as_they_came_and_stays_few_pieces() {
        let mut text = Text::new();
        let mut plain = String::new();
        for n in 0..20_000 {
            let piece = format!("{n} é\n");
            text.push(&piece);
            plain.push_str(&piece);
            assert!(text.pieces() <= 2 * 64, "{} pieces", text.pieces());
        }
        assert_eq!(text, plain);
        assert_eq!(text.len(), plain.len());
        assert_eq!(text.lines().count(), 20_000);
    }

    #[test]
    fn adding_to_a_shared_text_copies_what_was_added_not_what_was_there() {
        let mut text = Text::from("x".repeat(512 * 1024));
        let mut copied = 0;
        for _ in 0..1000 {
            let shared = text.clone();
            let before = text
                .pieces
                .iter()
                .map(|piece| Arc::as_ptr(&piece.text))
                .collect::<Vec<_>>();
            text.push(&"y".repeat(100));
            copied += text
                .pieces
                .iter()
                .filter(|piece| !before.contains(&Arc::as_ptr(&piece.text)))
                .map(Piece::len)
                .sum::<usize>();
            drop(shared);
        }
        // Each added byte is copied once per joining, a dozen times at most here; copying what was there would be
        // half a megabyte at every push.
        assert!(copied < 16 * 1000 * 100, "{copied} bytes copied for 100 000 added");
    }

    #[test]
    fn what_came_after_an_earlier_state_is_found_whatever_pieces_either_has() {
        let (mut text, mut whole) = (Text::new(), String::new());
        for n in 0..200 {
            let before = text.clone();
            let rebuilt = Text::from(whole.as_str());
            for _ in 0..n % 4 {
                let piece = format!("é{n}→");
                text.push(&piece);
                whole.push_str(&piece);
            }
            let added = &whole[before.len()..];
            assert_eq!(text.after(&before).as_deref(), Some(added));
            assert_eq!(
                text.after(&rebuilt).as_deref(),
                Some(added),
                "also without shared pieces"
            );
            assert_eq!(rebuilt.after(&text).is_some(), added.is_empty());
        }
        assert_eq!(text.after(&Text::new()), Some(whole));
        assert_eq!(Text::from("abx").after(&"aby".into()), None);
        let mut cut = Text::from("0123456789");
        let before = cut.clone();
        cut.push("ab");
        cut.keep_last(10);
        assert_eq!(cut.after(&before), None, "its start went");
    }

    #[test]
    fn its_start_goes_where_a_character_begins() {
        let mut text = Text::from("ab");
        for _ in 0..10 {
            text.push("éé");
        }
        assert!(text.keep_last(7));
        assert_eq!(text, "ééé");
        assert!(!text.keep_last(100));
        text.push("z");
        assert_eq!(text, "éééz");
        assert!(text.keep_last(1));
        assert_eq!(text, "z");
        assert!(text.keep_last(0));
        assert!(text.is_empty() && *text == *"");
    }
}
