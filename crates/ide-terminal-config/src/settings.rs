//! The sections of the terminal's settings and their defaults.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::profile::Profile;

/// What a terminal reads of its app's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    /// The profile new sessions start with.
    pub default_profile: String,
    /// The face the grid is drawn in.
    pub font: Font,
    /// The colours for the light and the dark appearance.
    pub theme: ThemeChoice,
    /// How the cursor looks.
    pub cursor: Cursor,
    /// How the terminal treats programs and keys.
    pub terminal: Terminal,
    /// The input field and suggestions (E7, E8).
    pub input: Input,
    /// Named sets of font, colours, shell, environment and folder (F161).
    #[serde(default, skip_serializing_if = "Vec::is_empty", rename = "profile")]
    pub profiles: Vec<Profile>,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            default_profile: "Default".into(),
            font: Font::default(),
            theme: ThemeChoice::default(),
            cursor: Cursor::default(),
            terminal: Terminal::default(),
            input: Input::default(),
            profiles: Vec::new(),
        }
    }
}

/// The face the grid is drawn in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Font {
    /// The family name, as the Font Book shows it.
    pub family: String,
    /// The size in points.
    pub size: f64,
    /// Ligatures where the face has them (F13).
    pub ligatures: bool,
    /// OpenType features (F13): `ss01` turns one on, `-calt` off, `cv05=2` picks an alternate.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
    /// Axes of a variable font by their tag, such as `wght = 450` (F13).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub variations: BTreeMap<String, f64>,
    /// Extra space between lines, as a multiple of the face's own.
    pub line_height: f64,
}

impl Default for Font {
    fn default() -> Font {
        Font {
            family: "SF Mono".into(),
            size: 13.0,
            ligatures: true,
            features: Vec::new(),
            variations: BTreeMap::new(),
            line_height: 1.0,
        }
    }
}

impl Font {
    /// The OpenType features as tag and value, ligatures turned off where the settings say so and no feature names
    /// them; entries that are no four-letter tag are left out.
    pub fn feature_settings(&self) -> Vec<(String, i32)> {
        let mut settings: Vec<(String, i32)> = self.features.iter().filter_map(|entry| feature(entry)).collect();
        if !self.ligatures {
            for tag in ["liga", "calt"] {
                if !settings.iter().any(|(known, _)| known == tag) {
                    settings.push((tag.to_string(), 0));
                }
            }
        }
        settings
    }

    /// The axes of a variable font as Core Text names them, the tag read as a big-endian number; tags that are not
    /// four letters are left out.
    pub fn variation_settings(&self) -> Vec<(u32, f64)> {
        self.variations
            .iter()
            .filter_map(|(tag, &value)| Some((four_letters(tag)?, value)))
            .collect()
    }
}

fn feature(entry: &str) -> Option<(String, i32)> {
    let entry = entry.trim();
    let (tag, value) = match entry.strip_prefix('-') {
        Some(tag) => (tag, 0),
        None => match entry.split_once('=') {
            Some((tag, value)) => (tag.trim(), value.trim().parse().ok()?),
            None => (entry.strip_prefix('+').unwrap_or(entry), 1),
        },
    };
    four_letters(tag)?;
    Some((tag.to_string(), value))
}

fn four_letters(tag: &str) -> Option<u32> {
    let bytes: [u8; 4] = tag.as_bytes().try_into().ok()?;
    bytes
        .iter()
        .all(|b| b.is_ascii_graphic())
        .then(|| u32::from_be_bytes(bytes))
}

/// The colours for the light and the dark appearance, following the system (F162).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeChoice {
    /// The theme in the light appearance.
    pub light: String,
    /// The theme in the dark appearance.
    pub dark: String,
    /// The least contrast text keeps against its background, 1 to 21; 1 leaves the theme's colours alone (F164).
    pub minimum_contrast: f64,
}

impl Default for ThemeChoice {
    fn default() -> ThemeChoice {
        ThemeChoice {
            light: crate::theme::builtin_name(false),
            dark: crate::theme::builtin_name(true),
            minimum_contrast: 1.0,
        }
    }
}

/// How the cursor looks (F166).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cursor {
    /// Its shape unless a program asks for another.
    pub style: CursorStyle,
    /// Whether it blinks.
    pub blink: bool,
    /// A faint band along the cursor's line.
    pub guide: bool,
}

impl Default for Cursor {
    fn default() -> Cursor {
        Cursor {
            style: CursorStyle::Block,
            blink: true,
            guide: false,
        }
    }
}

/// The cursor's shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorStyle {
    /// A filled cell.
    Block,
    /// A thin bar before the cell.
    Bar,
    /// A line under the cell.
    Underline,
}

/// How the terminal treats programs and keys.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Terminal {
    /// Lines of history a session keeps.
    pub scrollback: usize,
    /// Which ⌥ keys send Meta instead of typing characters.
    pub option_as_meta: OptionAsMeta,
    /// Copies a selection as soon as it is made (F218).
    pub copy_on_select: bool,
    /// Lets programs read the pasteboard through OSC 52; off, because a program on a remote host could read it.
    pub allow_clipboard_read: bool,
    /// Lets programs switch on the kitty keyboard protocol.
    pub kitty_keyboard: bool,
    /// Shell integration for zsh, bash and fish (F77).
    pub shell_integration: bool,
    /// The shell integration's `ssh` takes it along to the shell on the other host (F89).
    pub ssh_integration: bool,
    /// Marks each command as a block: the bar in the gutter, the header of a command scrolled away and its actions
    /// under the pointer (F78–F87).
    pub blocks: bool,
    /// Shows a paste first that would run commands or press keys, unless the program reads it as bracketed paste (F98).
    pub paste_protection: bool,
}

impl Default for Terminal {
    fn default() -> Terminal {
        Terminal {
            scrollback: 10_000,
            option_as_meta: OptionAsMeta::None,
            copy_on_select: false,
            allow_clipboard_read: false,
            kitty_keyboard: true,
            shell_integration: true,
            ssh_integration: true,
            blocks: false,
            paste_protection: true,
        }
    }
}

/// Which ⌥ keys send Meta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OptionAsMeta {
    /// Neither; ⌥ types characters such as `@` and `|` on German keyboards.
    None,
    /// The left one.
    Left,
    /// The right one.
    Right,
    /// Both.
    Both,
}

/// The input field and suggestions (E7, E8).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Input {
    /// New sessions start with the input field on.
    pub field: bool,
    /// Vim keys in the input field (F95).
    pub vim: bool,
    /// Suggestions while typing and the next command without input.
    pub suggestions: bool,
    /// The completion menu opens by itself while typing at the shell's prompt without the field.
    pub menu_as_you_type: bool,
    /// The parts of a command in the input field in colours of their own (F92).
    pub highlighting: bool,
    /// A command the shell cannot run underlined in red in the input field.
    pub underline_errors: bool,
}

impl Default for Input {
    fn default() -> Input {
        Input {
            field: false,
            vim: false,
            suggestions: true,
            menu_as_you_type: true,
            highlighting: true,
            underline_errors: true,
        }
    }
}
