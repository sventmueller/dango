//! A key with its modifiers as settings write it.

use std::fmt;
use std::str::FromStr;

/// A key with its modifiers, written `ctrl+alt+shift+cmd+key` in any order of the modifiers.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Chord {
    /// ⌃.
    pub ctrl: bool,
    /// ⌥.
    pub alt: bool,
    /// ⇧.
    pub shift: bool,
    /// ⌘.
    pub cmd: bool,
    /// The key: a character in lower case, or a name such as `enter`, `left` or `f5`.
    pub key: String,
}

/// Why a chord could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyError {
    /// The chord has no key after its modifiers.
    NoKey(String),
    /// A part is neither a modifier nor a key.
    Unknown(String),
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeyError::NoKey(chord) => write!(f, "`{chord}` has no key"),
            KeyError::Unknown(part) => write!(f, "`{part}` is no key"),
        }
    }
}

/// The names of keys that are not characters.
const NAMED: &[&str] = &[
    "enter",
    "tab",
    "space",
    "backspace",
    "delete",
    "escape",
    "left",
    "right",
    "up",
    "down",
    "home",
    "end",
    "pageup",
    "pagedown",
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
];

impl FromStr for Chord {
    type Err = KeyError;

    fn from_str(text: &str) -> Result<Chord, KeyError> {
        let mut chord = Chord {
            ctrl: false,
            alt: false,
            shift: false,
            cmd: false,
            key: String::new(),
        };
        let lower = text.trim().to_lowercase();
        let parts: Vec<&str> = if lower.ends_with("++") {
            let mut parts: Vec<&str> = lower[..lower.len() - 2].split('+').collect();
            parts.push("+");
            parts
        } else {
            lower.split('+').collect()
        };
        let Some((key, modifiers)) = parts.split_last() else {
            return Err(KeyError::NoKey(text.into()));
        };
        for modifier in modifiers {
            match *modifier {
                "ctrl" | "control" | "⌃" => chord.ctrl = true,
                "alt" | "opt" | "option" | "⌥" => chord.alt = true,
                "shift" | "⇧" => chord.shift = true,
                "cmd" | "command" | "super" | "⌘" => chord.cmd = true,
                other => return Err(KeyError::Unknown(other.into())),
            }
        }
        if key.is_empty() {
            return Err(KeyError::NoKey(text.into()));
        }
        if key.chars().count() != 1 && !NAMED.contains(key) {
            return Err(KeyError::Unknown((*key).into()));
        }
        chord.key = (*key).into();
        Ok(chord)
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [
            (self.ctrl, "ctrl+"),
            (self.alt, "alt+"),
            (self.shift, "shift+"),
            (self.cmd, "cmd+"),
        ] {
            if on {
                f.write_str(name)?;
            }
        }
        f.write_str(&self.key)
    }
}
