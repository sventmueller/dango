//! The kinds of content a package may bring, and which of them the app uses.

use serde::{Deserialize, Serialize};

use crate::id::Version;

/// A kind of content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Themes,
    IconThemes,
    Snippets,
    Languages,
    Grammars,
    LanguageServers,
    /// Servers of the Model Context Protocol.
    ContextServers,
    AgentServers,
    SlashCommands,
    /// Debuggers.
    DebugAdapters,
    /// Documentation the package indexes.
    Docs,
}

impl Kind {
    /// Every kind, in the order a page lists them.
    pub const ALL: [Kind; 11] = [
        Kind::Themes,
        Kind::IconThemes,
        Kind::Snippets,
        Kind::Languages,
        Kind::Grammars,
        Kind::LanguageServers,
        Kind::ContextServers,
        Kind::AgentServers,
        Kind::SlashCommands,
        Kind::DebugAdapters,
        Kind::Docs,
    ];

    /// The name the gallery gives the kind, as in `provides`.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Themes => "themes",
            Kind::IconThemes => "icon-themes",
            Kind::Snippets => "snippets",
            Kind::Languages => "languages",
            Kind::Grammars => "grammars",
            Kind::LanguageServers => "language-servers",
            Kind::ContextServers => "context-servers",
            Kind::AgentServers => "agent-servers",
            Kind::SlashCommands => "slash-commands",
            Kind::DebugAdapters => "debug-adapters",
            Kind::Docs => "docs",
        }
    }

    /// The kind the gallery calls `name`; none for one this version does not know.
    pub fn named(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// Whether this app uses such content (E532); the rest a page names as not used.
    pub fn is_used(self) -> bool {
        match self {
            Kind::Themes | Kind::IconThemes => true,
            Kind::Snippets | Kind::Languages | Kind::Grammars | Kind::LanguageServers => cfg!(feature = "languages"),
            Kind::ContextServers | Kind::AgentServers | Kind::SlashCommands | Kind::DebugAdapters | Kind::Docs => false,
        }
    }
}

/// The newest format of a package this crate reads.
pub(crate) const NEWEST_SCHEMA: u64 = 1;

/// The interfaces of a package's code the app can run (E549), oldest and newest.
pub(crate) const INTERFACES: [&str; 2] = ["0.1.0", "0.7.0"];

/// Whether the app can use a package's format and the interface its code was built for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    Works,
    /// It needs a newer version of the app (R200).
    TooNew,
    /// Its code uses an interface from before those the app runs.
    TooOld,
}

impl Support {
    /// Of a package in format `schema` whose code was built for `interface`, where it has some.
    pub(crate) fn of(schema: u64, interface: Option<&Version>) -> Support {
        let [oldest, newest] = INTERFACES.map(Version::order_of);
        match interface.map(Version::order) {
            _ if schema > NEWEST_SCHEMA => Support::TooNew,
            Some(own) if own > newest => Support::TooNew,
            Some(own) if own < oldest => Support::TooOld,
            _ => Support::Works,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_go_both_ways_and_are_those_kept_in_files() {
        for kind in Kind::ALL {
            assert_eq!(Kind::named(kind.name()), Some(kind));
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.name());
        }
        assert_eq!(Kind::named("holograms"), None);
    }

    #[test]
    fn snippets_and_languages_are_used_only_with_their_feature() {
        assert!(Kind::Themes.is_used() && Kind::IconThemes.is_used());
        assert_eq!(Kind::Snippets.is_used(), cfg!(feature = "languages"));
        assert_eq!(Kind::Languages.is_used(), cfg!(feature = "languages"));
        assert!(!Kind::ContextServers.is_used());
    }

    #[test]
    fn formats_and_interfaces_outside_the_range_are_told_apart() {
        let of = |schema, api: Option<&str>| {
            let api = api.map(|text| Version::new(text).unwrap());
            Support::of(schema, api.as_ref())
        };
        assert_eq!(of(0, None), Support::Works);
        assert_eq!(of(2, None), Support::TooNew);
        assert_eq!(of(1, Some("0.0.6")), Support::TooOld);
        assert_eq!(of(1, Some("0.1.0")), Support::Works);
        assert_eq!(of(1, Some("0.7.0")), Support::Works);
        assert_eq!(of(1, Some("0.8.0")), Support::TooNew);
    }
}
