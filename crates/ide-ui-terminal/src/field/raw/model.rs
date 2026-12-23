//! The suggestion and the completion menu at the shell's own prompt, without AppKit: what shows after the cursor,
//! which key takes it, and when the menu opens by itself.

use ide_terminal::{Point, TypedLine};

/// The suggestion drawn from the cursor on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ghost {
    /// Where the cursor was in the view when the suggestion was made; it shows only while the cursor is there.
    pub(crate) point: Point,
    /// What shows, cut to the room after the cursor.
    pub(crate) shown: String,
    /// The whole rest of the suggested line, which taking it types.
    rest: String,
    /// The line typed when the suggestion was made; it is taken only while the line is still that.
    typed: String,
    /// It is the one line meant, from the history or the only candidate, so Tab takes it.
    sure: bool,
}

/// A key at the prompt, held with neither ⇧, ⌥ nor ⌘.
#[derive(Debug, Clone, Copy)]
pub(super) struct PromptKey<'a> {
    pub(super) code: u16,
    /// What it types without its modifiers.
    pub(super) plain: &'a str,
    pub(super) control: bool,
}

impl Ghost {
    /// What `line`, suggested for `typed` with the cursor at `point`, shows after it; `sure` as the field of that name.
    pub(super) fn of(typed: &TypedLine, point: Point, line: &str, sure: bool) -> Option<Ghost> {
        let rest = line.strip_prefix(typed.text.as_str())?.lines().next()?;
        let room = room(typed);
        (!rest.is_empty() && room > 0).then(|| Ghost {
            point,
            shown: rest.chars().take(room).collect(),
            rest: rest.to_string(),
            typed: typed.text.clone(),
            sure,
        })
    }

    /// Whether the suggestion was made for `typed` with the cursor at `point`.
    pub(super) fn is_for(&self, typed: &TypedLine, point: Point) -> bool {
        typed.text == self.typed && point == self.point
    }

    /// What `key` types of the suggestion, if it takes it: all of it with →, End, ⌃F and ⌃E, and Tab where it is
    /// sure, its next word with ⌃→.
    pub(super) fn taken_by(&self, key: PromptKey) -> Option<&str> {
        match (key.code, key.plain, key.control) {
            (124, _, true) => Some(next_word(&self.rest)),
            (48, _, false) if self.sure => Some(&self.rest),
            (124 | 119, _, false) | (_, "f" | "e", true) => Some(&self.rest),
            _ => None,
        }
    }
}

/// How many cells after the cursor a suggestion may fill; one stays free before what is written after it, such as a
/// right prompt.
pub(super) fn room(typed: &TypedLine) -> usize {
    if typed.open {
        typed.room
    } else {
        typed.room.saturating_sub(1)
    }
}

/// The next word of `rest` with the spaces before it.
pub(in crate::field) fn next_word(rest: &str) -> &str {
    let spaces = rest.len() - rest.trim_start().len();
    let word = rest[spaces..].find(char::is_whitespace).unwrap_or(rest.len() - spaces);
    &rest[..spaces + word]
}

/// `line` up to its last word.
fn before_word(line: &str) -> &str {
    let start = line.rfind(char::is_whitespace).map_or(0, |at| at + 1);
    line.get(..start).unwrap_or_default()
}

/// The word whose menu the user closed, by the line before it; the menu does not open by itself again for that word.
#[derive(Debug, Default)]
pub(super) struct Dismissed(Option<String>);

impl Dismissed {
    /// The user closed the menu while `line` was typed.
    pub(super) fn close(&mut self, line: &str) {
        self.0 = Some(before_word(line).to_string());
    }

    /// Whether the menu opens by itself for the last word of `line`, which is long `enough` for one; a word deleted
    /// back to where the menu was closed, or a new prompt, lets it open again.
    pub(super) fn opens(&mut self, line: &str, enough: bool) -> bool {
        if self.0.as_ref().is_some_and(|closed| line.len() <= closed.len()) {
            self.0 = None;
        }
        let before = before_word(line);
        enough && before.len() < line.len() && self.0.as_deref() != Some(before)
    }
}

/// What a key does while the menu that opened by itself shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AutoMenuKey {
    TakeCandidate,
    /// The menu closes and the key goes on to the shell, which runs the line.
    RunLine,
    /// The menu stays closed for this word.
    Dismiss,
    /// The suggestion is taken where it shows, else the key does what `otherwise` says.
    TakeSuggestion {
        otherwise: Otherwise,
    },
    /// The menu's own key, if it has one.
    Menu,
    /// The shell's key.
    Pass,
}

/// What a key that found no suggestion to take does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Otherwise {
    TakeCandidate,
    Menu,
}

impl AutoMenuKey {
    /// What the key `code` does: until the selection `moved` the line and its suggestion count, after that the
    /// selected candidate.
    pub(super) fn of(code: u16, shift: bool, control: bool, moved: bool) -> AutoMenuKey {
        match code {
            _ if control => AutoMenuKey::Pass,
            36 | 76 if moved => AutoMenuKey::TakeCandidate,
            36 | 76 => AutoMenuKey::RunLine,
            53 => AutoMenuKey::Dismiss,
            48 if !shift && !moved => AutoMenuKey::TakeSuggestion {
                otherwise: Otherwise::TakeCandidate,
            },
            48 if !shift => AutoMenuKey::TakeCandidate,
            124 if !shift && !moved => AutoMenuKey::TakeSuggestion {
                otherwise: Otherwise::Menu,
            },
            _ => AutoMenuKey::Menu,
        }
    }
}

#[cfg(test)]
mod tests;
