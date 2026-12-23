//! The keyboard of a terminal view without AppKit: the text an input method composes, and which keys go straight to
//! the program.

use std::cell::{Cell, Ref, RefCell};

use ide_terminal::{Key, KeyCode, Modifiers};

/// The text an input method is composing.
#[derive(Default)]
pub(crate) struct Composition {
    text: RefCell<String>,
    /// The part of the text the input method selected, as location and length in UTF-16.
    selection: Cell<(usize, usize)>,
}

impl Composition {
    pub(crate) fn is_on(&self) -> bool {
        !self.text.borrow().is_empty()
    }

    pub(crate) fn text(&self) -> Ref<'_, String> {
        self.text.borrow()
    }

    pub(crate) fn set(&self, text: String, selection: (usize, usize)) {
        *self.text.borrow_mut() = text;
        self.selection.set(selection);
    }

    /// Ends the composition; whether there was one.
    pub(crate) fn end(&self) -> bool {
        !std::mem::take(&mut *self.text.borrow_mut()).is_empty()
    }

    /// The selected part while something is composed.
    pub(crate) fn selection(&self) -> Option<(usize, usize)> {
        self.is_on().then(|| self.selection.get())
    }

    /// Where the composed text lies, from 0 on, while there is any.
    pub(crate) fn range(&self) -> Option<(usize, usize)> {
        self.is_on().then(|| (0, self.text.borrow().encode_utf16().count()))
    }
}

/// Whether `key` goes straight to the program rather than through the input methods, as it types no text.
pub(crate) fn direct(key: &Key) -> bool {
    matches!(key.code, KeyCode::Named(_)) || key.keypad || key.modifiers.control || key.modifiers.alt
}

/// Whether the arrows and ⌫ with `held` move through the text as in text fields on a Mac, and then whether by words,
/// as with ⌥, rather than by lines, as with ⌘.
pub(crate) fn moves_by_words(held: Modifiers) -> Option<bool> {
    (!held.control && !held.shift && held.alt != held.command).then_some(held.alt)
}

#[cfg(test)]
mod tests {
    use ide_terminal::{KeyAction, NamedKey};

    use super::*;

    #[test]
    fn a_composition_counts_utf16_and_ends_once() {
        let composition = Composition::default();
        assert!(!composition.is_on());
        assert_eq!((composition.selection(), composition.range()), (None, None));
        composition.set("に😀".into(), (1, 2));
        assert_eq!(composition.selection(), Some((1, 2)));
        assert_eq!(composition.range(), Some((0, 3)));
        assert!(composition.end());
        assert!(!composition.end());
        assert_eq!(composition.selection(), None, "the selection goes with the text");
    }

    #[test]
    fn an_input_method_that_clears_its_text_composes_no_longer() {
        let composition = Composition::default();
        composition.set("a".into(), (1, 0));
        composition.set(String::new(), (0, 0));
        assert!(!composition.is_on());
    }

    #[test]
    fn only_keys_that_type_text_pass_through_the_input_methods() {
        let key = |modifiers, keypad| Key {
            code: KeyCode::Char('a'),
            modifiers,
            text: Some("a".into()),
            keypad,
            action: KeyAction::Press,
        };
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        assert!(!direct(&key(Modifiers::default(), false)));
        assert!(!direct(&key(shift, false)));
        assert!(direct(&key(Modifiers::default(), true)));
        assert!(direct(&key(
            Modifiers {
                control: true,
                ..Modifiers::default()
            },
            false
        )));
        assert!(direct(&key(
            Modifiers {
                alt: true,
                ..Modifiers::default()
            },
            false
        )));
        assert!(direct(&Key::named(NamedKey::Enter)));
    }

    #[test]
    fn option_moves_by_words_and_command_by_lines_but_not_both_nor_with_others() {
        let held = |alt, command, shift| Modifiers {
            alt,
            command,
            shift,
            ..Modifiers::default()
        };
        assert_eq!(moves_by_words(held(true, false, false)), Some(true));
        assert_eq!(moves_by_words(held(false, true, false)), Some(false));
        assert_eq!(moves_by_words(held(true, true, false)), None);
        assert_eq!(moves_by_words(held(false, false, false)), None);
        assert_eq!(moves_by_words(held(true, false, true)), None);
    }
}
