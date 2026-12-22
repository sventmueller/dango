//! The suggestion without the input field (E7, F94): what the history or the spec suggests for the line typed at the
//! prompt shows faint from the cursor on, as Warp draws it; →, ⌃F, ⌃E and End take it as typed keys, Tab where it is
//! the one line meant, ⌃→ its next word. Tab otherwise or ⌃Space opens the completion menu above the word. A shell
//! that draws suggestions of its own, such as fish or zsh with zsh-autosuggestions, keeps those, and Tab with them.

use std::cell::{Ref, RefCell};

use ide_terminal::{Point, TypedLine};
use ide_ui_terminal_render::tint::Tint;
use objc2::DefinedClass;
use objc2_app_kit::{NSEvent, NSEventModifierFlags};

use super::menu::{Caret, Opening};
use super::model::Phase;
use crate::TerminalView;

/// What a pass over the prompt's line saw: whether the terminal suggests there, and the line with the cursor.
type Seen = (bool, Option<(TypedLine, Point)>);

/// What the terminal draws at the shell's prompt without the field: the suggestion and the command's colours.
#[derive(Default)]
pub(crate) struct RawPrompt {
    /// The suggestion drawn from the cursor on.
    ghost: RefCell<Option<Ghost>>,
    /// The colours of the command typed at the prompt.
    tint: RefCell<Option<Tint>>,
    /// The line before the word whose menu the user closed, which does not open by itself again for that word.
    menu_closed: RefCell<Option<String>>,
    /// What the last pass over the prompt's line saw.
    seen: RefCell<Option<Seen>>,
}

/// The suggestion drawn from the cursor on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ghost {
    /// Where the cursor was in the view when the suggestion was made; it shows only while the cursor is there.
    pub(crate) point: Point,
    /// What shows, cut to the room after the cursor.
    pub(crate) shown: String,
    /// The whole rest of the suggested line, which taking it types.
    pub(crate) rest: String,
    /// The line typed when the suggestion was made; it is taken only while the line is still that.
    typed: String,
    /// It is the one line meant, from the history or the only candidate, so Tab takes it.
    sure: bool,
}

/// The rest's next word with the spaces before it, as ⌃→ takes it.
fn next_word(rest: &str) -> &str {
    let spaces = rest.len() - rest.trim_start().len();
    let word = rest[spaces..].find(char::is_whitespace).unwrap_or(rest.len() - spaces);
    &rest[..spaces + word]
}

impl RawPrompt {
    pub(crate) fn ghost(&self) -> Ref<'_, Option<Ghost>> {
        self.ghost.borrow()
    }

    pub(crate) fn tint(&self) -> Ref<'_, Option<Tint>> {
        self.tint.borrow()
    }

    /// Looks for the suggestion anew after the screen, the shell or the field changed, and draws it; an open menu
    /// follows the line instead, or closes once the prompt is gone.
    pub(crate) fn suggest(&self, view: &TerminalView) {
        *self.seen.borrow_mut() = Some(seen_now(view));
        let menu = &view.ivars().menu;
        if menu.raw_is_open() {
            match line(view) {
                Some(text) => menu.follow(view, &text),
                None => menu.close_quietly(),
            }
        }
        let ghost = self.ghost_now(view);
        let ghost_moved = *self.ghost.borrow() != ghost;
        if ghost_moved {
            *self.ghost.borrow_mut() = ghost;
        }
        if self.retint(view) || ghost_moved {
            view.ivars().screen.repaint(view);
        }
        self.menu_as_you_type(view);
    }

    /// `suggest` unless the line typed at the prompt and the cursor are as the last pass saw them, as on the rearmed
    /// frame after a key's echo; whatever else changes the suggestion asks for it itself.
    pub(crate) fn suggest_if_moved(&self, view: &TerminalView) {
        let seen = seen_now(view);
        if self.seen.borrow().as_ref() != Some(&seen) {
            self.suggest(view);
        }
    }

    /// Opens the menu by itself while a word is typed at the prompt, as the settings ask, unless the user closed it
    /// for this word.
    fn menu_as_you_type(&self, view: &TerminalView) {
        let menu = &view.ivars().menu;
        if !crate::host().config().input.menu_as_you_type || menu.raw_is_open() {
            return;
        }
        let text = line(view).unwrap_or_default();
        let closed = self.menu_closed.borrow().clone();
        // A word deleted back to where the menu was closed, or a new prompt, lets it open again.
        if closed.as_ref().is_some_and(|closed| text.len() <= closed.len()) {
            self.menu_closed.borrow_mut().take();
        }
        let word_start = text.rfind(char::is_whitespace).map_or(0, |at| at + 1);
        if !super::suggest::typed_enough(&text) || word_start == text.len() {
            return;
        }
        if self.menu_closed.borrow().as_deref() == text.get(..word_start) {
            return;
        }
        menu.open(view, true, &text, Opening::WhileTyping);
    }

    /// A key while the menu that opened by itself shows: Return runs the line until the selection moved and takes the
    /// selected candidate after, Escape closes the menu for this word, Tab and → take the suggestion until the
    /// selection moved and the selected candidate after; whether the key did.
    fn menu_key(&self, view: &TerminalView, event: &NSEvent, moved: bool) -> bool {
        let menu = &view.ivars().menu;
        let flags = event.modifierFlags();
        let shift = flags.contains(NSEventModifierFlags::Shift);
        if flags.contains(NSEventModifierFlags::Control) {
            return false;
        }
        match event.keyCode() {
            36 | 76 if moved => {
                menu.take_selected(view);
                true
            }
            36 | 76 => {
                menu.close_quietly();
                false
            }
            53 => {
                let line = line(view).unwrap_or_default();
                let word_start = line.rfind(char::is_whitespace).map_or(0, |at| at + 1);
                *self.menu_closed.borrow_mut() = line.get(..word_start).map(str::to_string);
                menu.close(view);
                true
            }
            48 | 124 if !shift && !moved && self.accept(view, event) => {
                menu.close_quietly();
                true
            }
            48 if !shift => {
                menu.take_selected(view);
                true
            }
            code => menu.key(view, code, shift, Caret::AtEnd).unwrap_or(false),
        }
    }

    fn ghost_now(&self, view: &TerminalView) -> Option<Ghost> {
        let menu = &view.ivars().menu;
        let explicit_menu = menu.raw_is_open() && menu.raw_auto().is_none_or(|(auto, _)| !auto);
        if !mode_suggests(view) || explicit_menu {
            return None;
        }
        let (typed, point) = view.with_session(|session| session.typed_line()).flatten()?;
        let text = typed.text;
        if !super::suggest::typed_enough(&text) || text.contains('\n') {
            return None;
        }
        let room = if typed.open {
            typed.room
        } else {
            typed.room.saturating_sub(1)
        };
        if room == 0 {
            return None;
        }
        let (line, sure) = view.ivars().completer.instant_line(view, &text)?;
        let rest = line.strip_prefix(text.as_str())?.lines().next()?.to_string();
        if rest.is_empty() {
            return None;
        }
        let shown = rest.chars().take(room).collect();
        Some(Ghost {
            point,
            shown,
            rest,
            typed: text,
            sure,
        })
    }

    /// A key at the shell's prompt: the open menu's keys first, then →, ⌃F, ⌃E or End take the suggestion that shows,
    /// Tab where it is the one line meant, and ⌃→ its next word; Tab otherwise or ⌃Space completes the word. Whether
    /// the key did.
    /// Where the terminal finds nothing, Tab goes to the shell's own completion.
    pub(crate) fn key(&self, view: &TerminalView, event: &NSEvent) -> bool {
        let flags = event.modifierFlags();
        if flags.intersects(NSEventModifierFlags::Option | NSEventModifierFlags::Command) {
            return false;
        }
        let shift = flags.contains(NSEventModifierFlags::Shift);
        let control = flags.contains(NSEventModifierFlags::Control);
        let menu = &view.ivars().menu;
        if let Some((true, moved)) = menu.raw_auto() {
            return self.menu_key(view, event, moved);
        }
        if menu.raw_is_open() {
            return !control && menu.key(view, event.keyCode(), shift, Caret::AtEnd).unwrap_or(false);
        }
        if self.accept(view, event) {
            return true;
        }
        let completes = matches!(
            (event.keyCode(), control, shift),
            (48, false, false) | (49, true, false)
        );
        let completed =
            completes && line(view).is_some_and(|text| !text.trim().is_empty()) && menu.complete_word(view, true);
        if completed {
            self.suggest(view);
        }
        completed
    }

    fn accept(&self, view: &TerminalView, event: &NSEvent) -> bool {
        let Some(ghost) = self.ghost.borrow().clone() else {
            return false;
        };
        let shows = view
            .with_session(|session| session.typed_line())
            .flatten()
            .is_some_and(|(typed, point)| typed.text == ghost.typed && point == ghost.point);
        let flags = event.modifierFlags();
        if !shows
            || flags
                .intersects(NSEventModifierFlags::Shift | NSEventModifierFlags::Option | NSEventModifierFlags::Command)
        {
            return false;
        }
        let control = flags.contains(NSEventModifierFlags::Control);
        let key = event
            .charactersIgnoringModifiers()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let typed = match (event.keyCode(), key.as_str(), control) {
            (124, _, true) => next_word(&ghost.rest).to_string(),
            (48, _, false) if ghost.sure => ghost.rest,
            (124 | 119, _, false) | (_, "f" | "e", true) => ghost.rest,
            _ => return false,
        };
        *self.ghost.borrow_mut() = None;
        view.ivars().screen.repaint(view);
        view.with_session(|session| session.type_bytes(typed));
        true
    }

    /// Finds the colours of the line typed at the prompt anew; whether they changed and the view has to be drawn.
    fn retint(&self, view: &TerminalView) -> bool {
        let tint = super::tint::find(view);
        if *self.tint.borrow() == tint {
            return false;
        }
        *self.tint.borrow_mut() = tint;
        true
    }
}

fn seen_now(view: &TerminalView) -> Seen {
    (
        mode_suggests(view),
        view.with_session(|session| session.typed_line()).flatten(),
    )
}

/// Whether the terminal suggests and completes at the shell's prompt now: the shell waits for input, without the
/// field, and draws no suggestions of its own.
fn mode_suggests(view: &TerminalView) -> bool {
    crate::host().config().input.suggestions && !view.ivars().completer.own_suggestions() && at_prompt(view)
}

/// Whether the shell waits for input at its prompt without the field, outside copy mode and composing.
pub(super) fn at_prompt(view: &TerminalView) -> bool {
    let ivars = view.ivars();
    !ivars.field.shown()
        && !view.in_copy_mode()
        && !ivars.keys.has_marked()
        && ivars.field.try_state(|state| state.phase == Phase::Input) == Some(true)
}

/// The line typed at the prompt while the terminal suggests there.
pub(super) fn line(view: &TerminalView) -> Option<String> {
    if !mode_suggests(view) {
        return None;
    }
    let (typed, _) = view.with_session(|session| session.typed_line()).flatten()?;
    (!typed.text.contains('\n')).then_some(typed.text)
}

impl TerminalView {
    /// The suggestion that shows without the field and what it was made from, for the self-test.
    #[cfg(feature = "selftest")]
    pub fn raw_suggestion(&self) -> String {
        let ivars = self.ivars();
        ivars.raw.suggest(self);
        let typed = self.with_session(|session| session.typed_line()).flatten();
        let shown = self.field_shown();
        let phase = ivars.field.with_state(|state| state.phase);
        format!(
            "{:?} (phase {phase:?}, own {}, field {shown}, typed {:?})",
            ivars.raw.ghost().as_ref().map(|ghost| ghost.shown.clone()),
            ivars.completer.own_suggestions(),
            typed.map(|(line, point)| (line.text, line.room, line.open, point.line, point.column)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_word_keeps_the_spaces_before_it() {
        assert_eq!(next_word("ommit -m x"), "ommit");
        assert_eq!(next_word(" -m x"), " -m");
        assert_eq!(next_word("x"), "x");
        assert_eq!(next_word(""), "");
    }
}
