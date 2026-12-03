//! Profiles (F161): named sets of font, theme, shell, environment and folder, each inheriting what it leaves out from
//! another profile and in the end from the settings themselves.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::settings::{Config, Font, ThemeChoice};

/// A profile as the file keeps it; what it leaves out comes from `inherits` or the settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// Its name.
    pub name: String,
    /// The profile it takes what it leaves out from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inherits: Option<String>,
    /// The face.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<Font>,
    /// The colours.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeChoice>,
    /// The program instead of the login shell.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<Vec<String>>,
    /// Variables set on top of the login shell's environment.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// The folder new sessions start in, unless they inherit one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directory: Option<PathBuf>,
}

/// Why a profile could not be resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    /// No profile has this name.
    Missing(String),
    /// The profiles inherit from one another in a circle.
    Circle(Vec<String>),
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProfileError::Missing(name) => write!(f, "no profile `{name}`"),
            ProfileError::Circle(names) => write!(f, "profiles inherit in a circle: {}", names.join(" → ")),
        }
    }
}

impl Config {
    /// The profile `name` with everything it inherits filled in; the name `Default` without a profile of that name
    /// is the settings themselves.
    pub fn profile(&self, name: &str) -> Result<Profile, ProfileError> {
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
}
