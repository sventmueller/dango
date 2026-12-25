//! A theme: its colours by role, its terminal colours and its code colours.

use std::collections::BTreeMap;

use crate::colour::Rgba;
use crate::role::Role;

/// How a kind of code looks; what is `None` stays as the text around it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CodeStyle {
    pub color: Option<Rgba>,
    pub background: Option<Rgba>,
    pub bold: bool,
    pub italic: bool,
}

/// The hues a theme lends to things that only have to differ, such as nested brackets.
pub type Accents = Vec<Rgba>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub dark: bool,
    /// Whether the author meant the window to let the desktop through.
    pub translucent: bool,
    pub accents: Accents,
    pub(crate) colors: BTreeMap<usize, Rgba>,
    /// The 16 ANSI colours: black, red, green, yellow, blue, magenta, cyan, white, then their bright forms.
    pub(crate) ansi: [Option<Rgba>; 16],
    pub(crate) code: BTreeMap<String, CodeStyle>,
}

const DARK_GROUND: Rgba = Rgba::hex(0x1E1E1E);
const LIGHT_GROUND: Rgba = Rgba::WHITE;
const DARK_TEXT: Rgba = Rgba::hex(0xE6E6E6);
const LIGHT_TEXT: Rgba = Rgba::hex(0x242424);

/// The terminal colours of a theme that names none, as xterm has them, a shade darker on light grounds.
const DARK_ANSI: [u32; 16] = [
    0x3B3B3B, 0xE05F65, 0x7FBF7F, 0xD9B460, 0x6CA0DC, 0xC082C8, 0x5FB3B3, 0xC8C8C8, 0x7A7A7A, 0xF07F85, 0x9FD89F,
    0xECCB80, 0x8CB8EC, 0xD8A0DF, 0x80CCCC, 0xF2F2F2,
];
const LIGHT_ANSI: [u32; 16] = [
    0x2C2C2C, 0xB3261E, 0x2E7D32, 0x8A5A00, 0x1F5FBF, 0x8E24AA, 0x007070, 0x8A8A8A, 0x5A5A5A, 0xC62828, 0x388E3C,
    0x9A6700, 0x2A6FD6, 0x9C27B0, 0x00838F, 0x6A6A6A,
];

impl Theme {
    /// An empty theme, every role of which falls back.
    pub fn new(name: impl Into<String>, dark: bool) -> Theme {
        Theme {
            name: name.into(),
            dark,
            translucent: false,
            accents: Vec::new(),
            colors: BTreeMap::new(),
            ansi: [None; 16],
            code: BTreeMap::new(),
        }
    }

    /// Gives `role` its own colour.
    pub fn set(&mut self, role: Role, colour: Rgba) {
        self.colors.insert(role as usize, colour);
    }

    /// The theme's colour for `role`, else that of the first role that stands in for it and has one.
    pub fn color(&self, role: Role) -> Rgba {
        self.named(role).unwrap_or_else(|| self.last_resort(role))
    }

    fn named(&self, role: Role) -> Option<Rgba> {
        self.colors
            .get(&(role as usize))
            .copied()
            .or_else(|| self.hue(role))
            .or_else(|| role.stand_ins().iter().find_map(|next| self.named(*next)))
    }

    /// The hue roles taken from the terminal's colours, where the theme names those.
    fn hue(&self, role: Role) -> Option<Rgba> {
        let at = match role {
            Role::Red => 1,
            Role::Added => 2,
            Role::Yellow => 3,
            Role::Blue => 4,
            Role::Purple => 5,
            Role::Teal => 6,
            _ => return None,
        };
        self.ansi[at]
    }

    fn last_resort(&self, role: Role) -> Rgba {
        match role {
            Role::Text
            | Role::TextMuted
            | Role::TextFaint
            | Role::TextDisabled
            | Role::Placeholder
            | Role::TextOnSelected
            | Role::Icon
            | Role::IconMuted
            | Role::Gray
            | Role::Ignored
            | Role::EditorText
            | Role::LineNumber
            | Role::LineNumberActive
            | Role::Invisible
            | Role::IndentGuideActive
            | Role::TerminalText => self.text(),
            Role::Red | Role::Deleted => self.ansi(1),
            Role::Green | Role::Added => self.ansi(2),
            Role::Orange | Role::Yellow | Role::Modified | Role::Conflict | Role::Brown => self.ansi(3),
            Role::Blue
            | Role::Indigo
            | Role::Accent
            | Role::Link
            | Role::Renamed
            | Role::Cursor
            | Role::BorderFocused => self.ansi(4),
            Role::Purple | Role::Pink => self.ansi(5),
            Role::Teal => self.ansi(6),
            Role::TextSelection | Role::Selected | Role::SelectedInactive | Role::SearchMatch => {
                self.ansi(4).faded(0.3)
            }
            Role::Fill
            | Role::Hover
            | Role::Border
            | Role::BorderFaint
            | Role::ActiveLine
            | Role::IndentGuide
            | Role::WrapGuide
            | Role::Occurrence
            | Role::ScrollThumb => self.text().faded(0.12),
            Role::Window
            | Role::Editor
            | Role::Sidebar
            | Role::TitleBar
            | Role::TabBar
            | Role::TabActive
            | Role::TabInactive
            | Role::StatusBar
            | Role::Raised
            | Role::Popover
            | Role::TerminalGround => {
                if self.dark {
                    DARK_GROUND
                } else {
                    LIGHT_GROUND
                }
            }
        }
    }

    fn text(&self) -> Rgba {
        let own = [Role::Text, Role::EditorText]
            .iter()
            .find_map(|role| self.colors.get(&(*role as usize)).copied());
        own.unwrap_or(if self.dark { DARK_TEXT } else { LIGHT_TEXT })
    }

    /// `role` as an opaque ground: a see-through one as it shows over the window.
    pub fn ground(&self, role: Role) -> Rgba {
        let base = if self.dark { DARK_GROUND } else { LIGHT_GROUND };
        self.color(role).over(self.color(Role::Window).over(base))
    }

    /// The terminal colour `index` of the 16, a bright one falling back to its normal form.
    pub fn ansi(&self, index: usize) -> Rgba {
        let index = index % 16;
        self.ansi[index].or(self.ansi[index % 8]).unwrap_or_else(|| {
            let table = if self.dark { DARK_ANSI } else { LIGHT_ANSI };
            Rgba::hex(table[index])
        })
    }

    /// How code called `name` looks: the theme's entry for it, else for the name without its last part, and so on.
    pub fn code(&self, name: &str) -> Option<CodeStyle> {
        let mut name = name;
        loop {
            if let Some(style) = self.code.get(name) {
                return Some(*style);
            }
            name = name.rsplit_once('.')?.0;
        }
    }

    /// Whether any kind of code is bold or italic.
    pub fn has_emphasis(&self) -> bool {
        self.code.values().any(|style| style.bold || style.italic)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_colour_comes_from_the_role_that_stands_in() {
        let mut theme = Theme::new("t", true);
        theme.set(Role::Window, Rgba::hex(0x102030));
        assert_eq!(theme.color(Role::TabInactive), Rgba::hex(0x102030));
        theme.set(Role::TabBar, Rgba::hex(0x405060));
        assert_eq!(theme.color(Role::TabInactive), Rgba::hex(0x405060));
        assert_eq!(theme.color(Role::StatusBar), Rgba::hex(0x102030));
    }

    #[test]
    fn an_empty_theme_is_readable_in_light_and_dark() {
        for dark in [true, false] {
            let theme = Theme::new("t", dark);
            let ground = theme.ground(Role::Editor);
            for role in [
                Role::Text,
                Role::TextMuted,
                Role::EditorText,
                Role::TerminalText,
                Role::Red,
                Role::Accent,
            ] {
                let contrast = theme.color(role).contrast(ground);
                assert!(contrast >= 4.5, "{role:?} dark {dark}: {contrast}");
            }
        }
    }

    #[test]
    fn code_falls_back_along_its_dotted_name() {
        let mut theme = Theme::new("t", true);
        let keyword = CodeStyle {
            bold: true,
            ..CodeStyle::default()
        };
        theme.code.insert("keyword".into(), keyword);
        assert_eq!(theme.code("keyword.control.import"), Some(keyword));
        assert_eq!(theme.code("keywords"), None);
        assert_eq!(theme.code(""), None);
    }
}
