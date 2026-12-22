//! The keys of the bar over the keyboard, by the program in front (E503), and what each sends.

use ide_companion::TypedKey;
use ide_keys::{InputModes, Key, Modifiers, NamedKey, encode_key};

use super::frames::Program;

/// A key of the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BarKey {
    Up,
    Down,
    Left,
    Right,
    Enter,
    /// A line break in the text being written.
    NewLine,
    Escape,
    Tab,
    BackTab,
    PageUp,
    PageDown,
    /// Holds Ctrl for the next key.
    Control,
    /// Ctrl-C.
    Interrupt,
    /// Ctrl with this letter, from a connected keyboard.
    Controlled(char),
    /// Types this character.
    Char(char),
}

/// The keys that stay in place whatever runs, so the thumb finds them.
pub(super) const FIXED: [BarKey; 2] = [BarKey::Up, BarKey::Down];

/// The keys after [`FIXED`] for `program`, the most used first, as the bar scrolls sideways.
pub(super) fn keys_for(program: Program) -> &'static [BarKey] {
    use BarKey::{BackTab, Char, Control, Enter, Escape, Interrupt, Left, NewLine, PageDown, PageUp, Right, Tab};
    match program {
        Program::Agent => &[
            NewLine,
            Escape,
            BackTab,
            Char('/'),
            Char('@'),
            Tab,
            Left,
            Right,
            Interrupt,
            Control,
            PageUp,
            PageDown,
            Enter,
        ],
        Program::Shell => &[
            Tab,
            Control,
            Interrupt,
            Char('|'),
            Char('~'),
            Char('/'),
            Char('-'),
            Left,
            Right,
            Escape,
            PageUp,
            PageDown,
        ],
        Program::Other => &[
            Escape,
            Control,
            Left,
            Right,
            Tab,
            PageUp,
            PageDown,
            Interrupt,
            Char('/'),
            Char(':'),
            BackTab,
            NewLine,
        ],
    }
}

/// The large keys that stay when the keyboard is away, which answer a question of an agent.
pub(super) const AWAY: [BarKey; 4] = [BarKey::Escape, BarKey::Up, BarKey::Down, BarKey::Enter];

/// The keys beside [`AWAY`] where they go as commands, Ctrl-C first, which every Mac takes.
pub(super) const COMMANDS: [BarKey; 6] = [
    BarKey::Interrupt,
    BarKey::NewLine,
    BarKey::BackTab,
    BarKey::Tab,
    BarKey::Left,
    BarKey::Right,
];

impl BarKey {
    /// Whether holding it down repeats it.
    pub(super) fn repeats(self) -> bool {
        matches!(
            self,
            BarKey::Up | BarKey::Down | BarKey::Left | BarKey::Right | BarKey::PageUp | BarKey::PageDown
        )
    }

    /// The key as a command over iCloud names it (E501); `None` for one it has no name for.
    pub(super) fn named(self) -> Option<TypedKey> {
        Some(match self {
            BarKey::Up => TypedKey::Up,
            BarKey::Down => TypedKey::Down,
            BarKey::Left => TypedKey::Left,
            BarKey::Right => TypedKey::Right,
            BarKey::Enter => TypedKey::Enter,
            BarKey::NewLine => TypedKey::NewLine,
            BarKey::Escape => TypedKey::Escape,
            BarKey::Tab => TypedKey::Tab,
            BarKey::BackTab => TypedKey::BackTab,
            BarKey::PageUp
            | BarKey::PageDown
            | BarKey::Control
            | BarKey::Interrupt
            | BarKey::Controlled(_)
            | BarKey::Char(_) => return None,
        })
    }

    /// What it sends to a program in `modes`, with Ctrl when `control` is held; empty for Ctrl itself.
    pub(super) fn bytes(self, control: bool, modes: &InputModes) -> Vec<u8> {
        let held = Modifiers {
            control,
            ..Modifiers::default()
        };
        let named = |key| encode_key(&Key::named(key).with(held), modes);
        match self {
            BarKey::Up => named(NamedKey::Up),
            BarKey::Down => named(NamedKey::Down),
            BarKey::Left => named(NamedKey::Left),
            BarKey::Right => named(NamedKey::Right),
            BarKey::Enter => named(NamedKey::Enter),
            BarKey::Escape => named(NamedKey::Escape),
            BarKey::Tab => named(NamedKey::Tab),
            BarKey::PageUp => named(NamedKey::PageUp),
            BarKey::PageDown => named(NamedKey::PageDown),
            BarKey::NewLine => new_line(modes),
            BarKey::BackTab => encode_key(&Key::named(NamedKey::Tab).with(shift()), modes),
            BarKey::Interrupt => typed('c', true, modes),
            BarKey::Controlled(c) => typed(c, true, modes),
            BarKey::Char(c) => typed(c, control, modes),
            BarKey::Control => Vec::new(),
        }
    }
}

fn shift() -> Modifiers {
    Modifiers {
        shift: true,
        ..Modifiers::default()
    }
}

/// ⇧Enter where the program tells it from Enter, else Ctrl-J, which Claude Code reads as a line break in every
/// terminal.
fn new_line(modes: &InputModes) -> Vec<u8> {
    let shifted = encode_key(&Key::named(NamedKey::Enter).with(shift()), modes);
    if shifted == encode_key(&Key::named(NamedKey::Enter), modes) {
        b"\n".to_vec()
    } else {
        shifted
    }
}

/// What character `c` of the keyboard sends, Return as Enter.
pub(super) fn typed(c: char, control: bool, modes: &InputModes) -> Vec<u8> {
    if c == '\n' {
        return BarKey::Enter.bytes(control, modes);
    }
    let held = Modifiers {
        control,
        ..Modifiers::default()
    };
    encode_key(&Key::text(c).with(held), modes)
}

/// What the keyboard's delete key sends.
pub(super) fn backspace(modes: &InputModes) -> Vec<u8> {
    encode_key(&Key::named(NamedKey::Backspace), modes)
}
