//! The field's text view with Vim keys (F95): turns key presses into `VimKey`s, hands them to the field's Vim state
//! and shows what it answers, its mode in the grey hint.

use ide_terminal::NamedKey;
use objc2::DefinedClass;
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSTextView};
use objc2_foundation::NSRange;

use crate::TerminalView;
use crate::held::field::vim::{Answer, VimKey};
use crate::held::field::{set_text, text_of};

/// The Vim key of a key press; none for one with ⌘, which belongs to the menus, or one Vim has no use for.
fn key_of(event: &NSEvent) -> Option<VimKey> {
    let flags = event.modifierFlags();
    if flags.contains(NSEventModifierFlags::Command) {
        return None;
    }
    if let Some(named) = crate::keys::named(event.keyCode()) {
        return Some(match named {
            NamedKey::Escape => VimKey::Escape,
            NamedKey::Enter => VimKey::Enter,
            NamedKey::Backspace => VimKey::Backspace,
            NamedKey::Up => VimKey::Up,
            NamedKey::Down => VimKey::Down,
            NamedKey::Left => VimKey::Left,
            NamedKey::Right => VimKey::Right,
            NamedKey::Home => VimKey::Home,
            NamedKey::End => VimKey::End,
            _ => return None,
        });
    }
    if flags.contains(NSEventModifierFlags::Control) {
        let plain = event.charactersIgnoringModifiers()?.to_string();
        return plain.chars().next().map(|c| VimKey::Ctrl(c.to_ascii_lowercase()));
    }
    event.characters()?.to_string().chars().next().map(VimKey::Char)
}

/// The UTF-16 offset of the character `chars` characters into `text`, as the text view counts.
fn utf16_of(text: &str, chars: usize) -> usize {
    text.chars().take(chars).map(char::len_utf16).sum()
}

/// The characters before the UTF-16 offset `utf16` in `text`.
fn chars_of(text: &str, utf16: usize) -> usize {
    let mut units = 0;
    text.chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= utf16
        })
        .count()
}

/// Handles `event` with Vim's keys while the setting asks for them; `None` for a key the field handles as
/// without Vim, as most are in Insert mode.
pub(super) fn vim_key(text_view: &NSTextView, view: &TerminalView, event: &NSEvent) -> Option<bool> {
    if !crate::host::settings_host().config().input.vim {
        return None;
    }
    let key = key_of(event)?;
    let field = &view.ivars().field;
    let normal = field.with_state(|state| state.vim.mode()) != ide_vim::Mode::Insert;
    if normal && key == VimKey::Ctrl('c') {
        field.with_state(|state| state.vim.reset());
        set_text(text_view, "");
        return Some(true);
    }
    vim_feed(text_view, view, key)
}

/// Feeds `key` to the field's Vim state and carries out the answer.
pub(super) fn vim_feed(text_view: &NSTextView, view: &TerminalView, key: VimKey) -> Option<bool> {
    let text = text_of(text_view);
    let caret = chars_of(&text, text_view.selectedRange().location);
    let field = &view.ivars().field;
    let answer = field.with_state(|state| state.vim.key(key, &text, caret));
    match answer {
        Answer::Pass => return None,
        Answer::Submit => field.submit(view),
        Answer::History(older) => {
            field.history(older);
            let text = text_of(text_view);
            let length = text.chars().count();
            let answer = field.with_state(|state| {
                state.vim.reset();
                state.vim.key(VimKey::Escape, &text, length)
            });
            vim_show(text_view, view, answer);
        }
        answer @ Answer::Show { .. } => vim_show(text_view, view, answer),
    }
    Some(true)
}

fn vim_show(text_view: &NSTextView, view: &TerminalView, answer: Answer) {
    let Answer::Show {
        text,
        caret,
        selected,
        copy,
    } = answer
    else {
        return;
    };
    if text != text_of(text_view) {
        set_text(text_view, &text);
    }
    let start = utf16_of(&text, caret);
    let end = utf16_of(&text, caret + selected);
    text_view.setSelectedRange(NSRange::new(start, end - start));
    if let Some(copy) = copy {
        crate::clip::store(&copy);
    }
    let part = &view.ivars().field;
    let status = part.with_state(|state| state.vim.status());
    if let Some(status) = status
        && let Some(field) = part.input()
    {
        field.set_hint(Some(&status));
    }
}

impl TerminalView {
    /// Feeds `keys`, written as Vim writes them, to the field as if the setting asked for Vim keys, typing what Insert
    /// mode passes on; says the field's text, selection and mode.
    #[cfg(feature = "selftest")]
    pub fn field_vim_keys(&self, keys: &str) -> String {
        let Some(text_view) = self.ivars().field.input().map(|field| field.text.clone()) else {
            return "no field".into();
        };
        for key in crate::held::field::vim::parse(keys) {
            if vim_feed(&text_view, self, key).is_none()
                && let VimKey::Char(c) = key
            {
                let text = text_of(&text_view);
                let at = chars_of(&text, text_view.selectedRange().location);
                let mut chars: Vec<char> = text.chars().collect();
                chars.insert(at.min(chars.len()), c);
                let typed: String = chars.into_iter().collect();
                set_text(&text_view, &typed);
                text_view.setSelectedRange(NSRange::new(utf16_of(&typed, at + 1), 0));
            }
        }
        let range = text_view.selectedRange();
        format!(
            "text {:?} selection {}+{} mode {:?}",
            text_of(&text_view),
            range.location,
            range.length,
            self.ivars().field.with_state(|state| state.vim.mode())
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_turn_between_characters_and_utf16() {
        let text = "a😀b";
        assert_eq!(utf16_of(text, 2), 3);
        assert_eq!(chars_of(text, 3), 2);
        assert_eq!(chars_of(text, 0), 0);
        assert_eq!(chars_of(text, 99), 3);
    }
}
