//! What the user chose for the app's look, as both apps keep it in their settings.

use serde::{Deserialize, Serialize};

/// The highest share of the ground, in percent, that the user can let through (E542).
pub const MOST_TRANSPARENT: u8 = 80;

/// Which theme the app shows in; without one it has the system's colours.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Choice {
    /// Whether a theme is on; the names below stay while it is off.
    pub themed: bool,
    /// The theme in light and dark alike.
    pub theme: String,
    /// Whether the app changes between `light` and `dark` as macOS does.
    pub follow_system: bool,
    pub light: String,
    pub dark: String,
    /// Whether faint text of a theme is raised to a readable contrast (E541).
    pub raise: bool,
    /// The set of file icons; empty for the app's own.
    pub icons: String,
}

impl Default for Choice {
    fn default() -> Choice {
        Choice {
            themed: false,
            theme: String::new(),
            follow_system: false,
            light: String::new(),
            dark: String::new(),
            raise: true,
            icons: String::new(),
        }
    }
}

impl Choice {
    /// The name of the theme to show while macOS is `dark` or not; none for the system's colours.
    pub fn wanted(&self, dark: bool) -> Option<&str> {
        let name = match (self.follow_system, dark) {
            (false, _) => &self.theme,
            (true, true) => &self.dark,
            (true, false) => &self.light,
        };
        (self.themed && !name.is_empty()).then_some(name.as_str())
    }
}

/// The parts of a window whose transparency the user sets apart from each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    /// Sidebars and bars.
    Frame,
    /// Code, chat and terminals.
    Content,
}

impl Area {
    pub const ALL: [Area; 2] = [Area::Frame, Area::Content];
}

/// How much of the desktop shows through the windows, which each Mac keeps for itself: the share of the ground that
/// goes, in whole percent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Transparency {
    pub frame: u8,
    pub content: u8,
}

impl Transparency {
    pub fn of(self, area: Area) -> u8 {
        match area {
            Area::Frame => self.frame,
            Area::Content => self.content,
        }
    }

    pub fn set(&mut self, area: Area, percent: u8) {
        match area {
            Area::Frame => self.frame = percent,
            Area::Content => self.content = percent,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pair_follows_the_system_and_a_single_theme_does_not() {
        let mut choice = Choice {
            themed: true,
            theme: "One".into(),
            light: "Day".into(),
            dark: "Night".into(),
            ..Choice::default()
        };
        assert_eq!([choice.wanted(false), choice.wanted(true)], [Some("One"); 2]);
        choice.follow_system = true;
        assert_eq!(
            [choice.wanted(false), choice.wanted(true)],
            [Some("Day"), Some("Night")]
        );
        choice.themed = false;
        assert_eq!(choice.wanted(true), None);
    }

    #[test]
    fn a_theme_not_chosen_yet_leaves_the_systems_colours() {
        let choice = Choice {
            themed: true,
            ..Choice::default()
        };
        assert_eq!(choice.wanted(true), None);
    }

    #[test]
    fn missing_and_unknown_settings_leave_the_defaults() {
        let read: Choice = serde_json::from_str(r#"{"themed": true, "later": 1}"#).unwrap();
        assert!(read.themed && read.raise);
        assert_eq!(
            serde_json::from_str::<Transparency>("{}").unwrap(),
            Transparency::default()
        );
    }
}
