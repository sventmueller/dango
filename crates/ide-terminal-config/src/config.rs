//! The settings a terminal reads as one, and what its profiles make of them (F161).

use serde::{Deserialize, Serialize};

use crate::profile::{Profile, ProfileError};
use crate::settings::{Cursor, Font, Input, Terminal, ThemeChoice};

/// What a terminal reads of its app's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    /// The profile new sessions start with.
    pub default_profile: String,
    pub font: Font,
    pub theme: ThemeChoice,
    pub cursor: Cursor,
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

impl Config {
    /// The profile `name` and those it inherits from, nearest first.
    fn chain(&self, name: &str) -> Result<Vec<&Profile>, ProfileError> {
        let mut chain = Vec::new();
        let mut next = Some(name.to_string());
        while let Some(current) = next {
            if chain.iter().any(|p: &&Profile| p.name == current) {
                let mut names: Vec<String> = chain.iter().map(|p| p.name.clone()).collect();
                names.push(current);
                return Err(ProfileError::Circle(names));
            }
            match self.profiles.iter().find(|p| p.name == current) {
                Some(profile) => {
                    next = profile.inherits.clone();
                    chain.push(profile);
                }
                None if current == "Default" || !chain.is_empty() && current == self.default_profile => next = None,
                None => return Err(ProfileError::Missing(current)),
            }
        }
        Ok(chain)
    }

    /// The profile `name` with everything it inherits filled in; the name `Default` without a profile of that name
    /// is the settings themselves.
    pub fn profile(&self, name: &str) -> Result<Profile, ProfileError> {
        let chain = self.chain(name)?;
        let mut resolved = Profile {
            name: name.to_string(),
            font: Some(self.font.clone()),
            theme: Some(self.theme.clone()),
            ..Profile::default()
        };
        for profile in chain.iter().rev() {
            if profile.font.is_some() {
                resolved.font.clone_from(&profile.font);
            }
            if profile.theme.is_some() {
                resolved.theme.clone_from(&profile.theme);
            }
            if profile.command.is_some() {
                resolved.command.clone_from(&profile.command);
            }
            if profile.directory.is_some() {
                resolved.directory.clone_from(&profile.directory);
            }
            resolved
                .env
                .extend(profile.env.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        Ok(resolved)
    }

    /// The colours the default profile sets or inherits from another; none where it leaves them to the settings.
    pub fn own_theme(&self) -> Option<&ThemeChoice> {
        let chain = self.chain(&self.default_profile).ok()?;
        chain.into_iter().find_map(|profile| profile.theme.as_ref())
    }

    /// The face of the default profile, the settings' own where it names none or cannot be resolved.
    pub fn face(&self) -> Font {
        self.profile(&self.default_profile)
            .ok()
            .and_then(|profile| profile.font)
            .unwrap_or_else(|| self.font.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str, inherits: Option<&str>) -> Profile {
        Profile {
            name: name.into(),
            inherits: inherits.map(str::to_string),
            ..Profile::default()
        }
    }

    #[test]
    fn a_profile_takes_what_it_leaves_out_and_a_circle_is_an_error() {
        let mut base = named("base", None);
        base.command = Some(vec!["fish".into()]);
        let config = Config {
            profiles: vec![
                base,
                named("work", Some("base")),
                named("a", Some("b")),
                named("b", Some("a")),
            ],
            ..Config::default()
        };
        assert_eq!(config.profile("work").unwrap().command, Some(vec!["fish".into()]));
        assert!(matches!(config.profile("a"), Err(ProfileError::Circle(_))));
        assert_eq!(config.profile("none"), Err(ProfileError::Missing("none".into())));
        assert_eq!(config.face(), config.font);
    }

    #[test]
    fn the_default_profiles_own_colours_are_told_from_the_settings() {
        let mut base = named("base", None);
        base.theme = Some(ThemeChoice {
            dark: "Dusk".into(),
            ..ThemeChoice::default()
        });
        let mut config = Config {
            profiles: vec![base, named("work", Some("base")), named("bare", None)],
            ..Config::default()
        };
        assert_eq!(config.own_theme(), None);
        config.default_profile = "bare".into();
        assert_eq!(config.own_theme(), None);
        config.default_profile = "work".into();
        assert_eq!(config.own_theme().map(|theme| theme.dark.as_str()), Some("Dusk"));
    }
}
