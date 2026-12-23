//! What the iPhone types into a terminal over iCloud (E501), as the bytes the program in front reads.

use ide_keys::{InputModes, Key, Modifiers, NamedKey, encode_key, encode_paste};

use crate::{Action, TypedKey};

/// How many keys an [`Action::TypeKeys`] presses at most.
pub const MOST_KEYS: usize = 64;

/// What an [`Action::TypeKeys`] or an [`Action::TypeText`] types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typing<'a> {
    Keys(&'a [TypedKey]),
    /// A pasted text, with Enter after it where `enter` says so.
    Text {
        text: &'a str,
        enter: bool,
    },
}

/// Why a terminal takes no [`Typing`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfit {
    /// More than [`MOST_KEYS`].
    TooManyKeys,
    /// The text holds control characters besides line breaks and tabs, which a program would take for keys.
    ControlCharacters,
}

impl Action {
    /// What it types, the terminal and the program the iPhone saw running there; `None` for every other action.
    pub fn typing(&self) -> Option<(&str, Typing<'_>, Option<&str>)> {
        match self {
            Action::TypeKeys { session, keys, running } => Some((session, Typing::Keys(keys), running.as_deref())),
            Action::TypeText {
                session,
                text,
                enter,
                running,
            } => Some((session, Typing::Text { text, enter: *enter }, running.as_deref())),
            _ => None,
        }
    }
}

impl Typing<'_> {
    pub fn check(&self) -> Result<(), Unfit> {
        match self {
            Typing::Keys(keys) if keys.len() > MOST_KEYS => Err(Unfit::TooManyKeys),
            Typing::Text { text, .. }
                if (text.replace("\r\n", "\n").chars()).any(|c| c.is_control() && c != '\n' && c != '\t') =>
            {
                Err(Unfit::ControlCharacters)
            }
            Typing::Keys(_) | Typing::Text { .. } => Ok(()),
        }
    }

    /// The bytes for a program that reads its input in `modes`.
    pub fn bytes(&self, modes: &InputModes) -> Vec<u8> {
        match self {
            Typing::Keys(keys) => keys.iter().flat_map(|key| key.bytes(modes)).collect(),
            Typing::Text { text, enter } => {
                let mut bytes = encode_paste(text, modes);
                if *enter {
                    bytes.extend(TypedKey::Enter.bytes(modes));
                }
                bytes
            }
        }
    }
}

impl TypedKey {
    /// What it sends to a program that reads its input in `modes`.
    pub fn bytes(self, modes: &InputModes) -> Vec<u8> {
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        let press = |key| encode_key(&Key::named(key), modes);
        match self {
            TypedKey::Up => press(NamedKey::Up),
            TypedKey::Down => press(NamedKey::Down),
            TypedKey::Left => press(NamedKey::Left),
            TypedKey::Right => press(NamedKey::Right),
            TypedKey::Enter => press(NamedKey::Enter),
            TypedKey::Escape => press(NamedKey::Escape),
            TypedKey::Tab => press(NamedKey::Tab),
            TypedKey::BackTab => encode_key(&Key::named(NamedKey::Tab).with(shift), modes),
            TypedKey::NewLine => {
                let shifted = encode_key(&Key::named(NamedKey::Enter).with(shift), modes);
                // A program that cannot tell ⇧Enter from Enter would send the text; Ctrl-J breaks the line there.
                if shifted == press(NamedKey::Enter) {
                    b"\n".to_vec()
                } else {
                    shifted
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use ide_keys::KittyFlags;

    use super::*;

    #[test]
    fn a_key_sends_what_the_programs_modes_ask_for() {
        let plain = InputModes::default();
        let application = InputModes {
            app_cursor: true,
            ..plain
        };
        assert_eq!(TypedKey::Up.bytes(&plain), b"\x1b[A");
        assert_eq!(TypedKey::Up.bytes(&application), b"\x1bOA");
        assert_eq!(TypedKey::BackTab.bytes(&plain), b"\x1b[Z");
        assert_eq!(TypedKey::Escape.bytes(&plain), b"\x1b");
        let keys = Typing::Keys(&[TypedKey::Down, TypedKey::Enter]);
        assert_eq!(keys.bytes(&plain), b"\x1b[B\r");
    }

    #[test]
    fn a_line_break_never_reads_as_enter() {
        let plain = InputModes::default();
        let kitty = InputModes {
            kitty: KittyFlags(1),
            ..plain
        };
        assert_eq!(TypedKey::NewLine.bytes(&plain), b"\n");
        assert_eq!(TypedKey::NewLine.bytes(&kitty), b"\x1b[13;2u");
    }

    #[test]
    fn a_text_goes_as_one_paste_where_the_program_takes_one() {
        let bracketed = InputModes {
            bracketed_paste: true,
            ..InputModes::default()
        };
        let text = |enter| Typing::Text { text: "a\nb", enter };
        assert_eq!(text(true).bytes(&bracketed), b"\x1b[200~a\nb\x1b[201~\r");
        assert_eq!(text(false).bytes(&InputModes::default()), b"a\rb");
    }

    #[test]
    fn control_characters_and_a_flood_of_keys_are_refused() {
        let text = |text| Typing::Text { text, enter: false }.check();
        assert_eq!(text("a\r\n\tb\n"), Ok(()));
        for held in ["a\u{1b}[A", "a\rb", "a\u{3}", "a\u{9b}A"] {
            assert_eq!(text(held), Err(Unfit::ControlCharacters), "{held:?}");
        }
        let keys = [TypedKey::Down; MOST_KEYS + 1];
        assert_eq!(Typing::Keys(&keys).check(), Err(Unfit::TooManyKeys));
        assert_eq!(Typing::Keys(&keys[1..]).check(), Ok(()));
    }
}
