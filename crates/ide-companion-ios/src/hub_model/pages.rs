//! The pages beside the conversation, and what one of them read last from the server.

use ide_companion::deliver::Failure;
use splat_i18n::t;

/// A page of the central workspace that opens from its start page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Area {
    Drafts,
    Tasks,
    Plans,
    Memory,
    Search,
    Settings,
}

impl Area {
    pub(crate) const ALL: [Area; 6] = [
        Area::Drafts,
        Area::Tasks,
        Area::Plans,
        Area::Memory,
        Area::Search,
        Area::Settings,
    ];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Area::Drafts => t("Entwürfe"),
            Area::Tasks => t("Aufgaben"),
            Area::Plans => t("Automationen"),
            Area::Memory => t("Gedächtnis"),
            Area::Search => t("Im Verlauf suchen"),
            Area::Settings => t("Einstellungen der Zentrale"),
        }
    }

    /// The name of an SF Symbol.
    pub(crate) fn symbol(self) -> &'static str {
        match self {
            Area::Drafts => "square.and.pencil",
            Area::Tasks => "checklist",
            Area::Plans => "clock.arrow.2.circlepath",
            Area::Memory => "brain",
            Area::Search => "magnifyingglass",
            Area::Settings => "gearshape",
        }
    }

    /// What `-open hub/<name>` calls it.
    fn name(self) -> &'static str {
        match self {
            Area::Drafts => "drafts",
            Area::Tasks => "tasks",
            Area::Plans => "plans",
            Area::Memory => "memory",
            Area::Search => "search",
            Area::Settings => "settings",
        }
    }

    /// The page `path` names, and what of it to open after a slash.
    pub(crate) fn named(path: &str) -> Option<(Area, Option<&str>)> {
        let (name, rest) = path
            .split_once('/')
            .map_or((path, None), |(name, rest)| (name, Some(rest)));
        let area = Area::ALL.into_iter().find(|area| area.name() == name)?;
        Some((area, rest))
    }
}

/// What a page shows of the server, and whether that still counts.
#[derive(Debug)]
pub(crate) struct Reading<T> {
    what: Option<T>,
    /// Why the server said nothing when it was asked last.
    away: Option<String>,
    turn: u64,
}

impl<T> Default for Reading<T> {
    fn default() -> Reading<T> {
        Reading {
            what: None,
            away: None,
            turn: 0,
        }
    }
}

impl<T: PartialEq> Reading<T> {
    /// Begins to ask, for [`Self::take`]; what was asked before counts no longer, as a change may lie between.
    pub(crate) fn begin(&mut self) -> u64 {
        self.turn += 1;
        self.turn
    }

    /// Takes in what the asking of `turn` brought; whether something reads differently now.
    pub(crate) fn take(&mut self, turn: u64, found: Result<T, Failure>) -> bool {
        if turn != self.turn {
            return false;
        }
        match found {
            Ok(what) => {
                let same = self.away.is_none() && self.what.as_ref() == Some(&what);
                self.away = None;
                self.what = Some(what);
                !same
            }
            Err(why) => {
                let same = self.away.as_deref() == Some(why.reason());
                self.away = Some(why.into_reason());
                !same
            }
        }
    }

    pub(crate) fn what(&self) -> Option<&T> {
        self.what.as_ref()
    }

    pub(crate) fn away(&self) -> Option<&str> {
        self.away.as_deref()
    }

    /// Whether what shows is what the server has, so the user may change it.
    pub(crate) fn is_current(&self) -> bool {
        self.what.is_some() && self.away.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_names_a_page_and_what_of_it_opens() {
        assert_eq!(Area::named("drafts/d1"), Some((Area::Drafts, Some("d1"))));
        assert_eq!(Area::named("settings"), Some((Area::Settings, None)));
        assert_eq!(Area::named("end"), None);
        for area in Area::ALL {
            assert_eq!(Area::named(area.name()), Some((area, None)));
            assert!(!area.title().is_empty() && !area.symbol().is_empty());
        }
    }

    #[test]
    fn only_the_last_asking_counts_and_a_silent_server_leaves_what_was_there() {
        let mut reading = Reading::default();
        let early = reading.begin();
        let late = reading.begin();
        assert!(reading.take(late, Ok(2)));
        assert!(!reading.take(early, Ok(1)), "asked before a change");
        assert!(!reading.take(late, Ok(2)), "nothing new");
        assert!(reading.take(late, Err(Failure::Lost("Away.".into()))));
        assert_eq!((reading.what(), reading.away()), (Some(&2), Some("Away.")));
        assert!(!reading.is_current());
        assert!(reading.take(late, Ok(2)), "it is back");
        assert!(reading.is_current());
    }
}
