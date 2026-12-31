//! The settings of the central workspace as the iPhone changes them: what the server has, and the call that a control
//! asks for by what the server has at that moment.

use ide_automations::Moment;
use ide_central::model::operator::Offered;
use ide_central::model::settings::{Reach, service_switched, services_turned, switched};
use ide_central::wire::{Call, CentralSettings, CentralSources, Operator, Operators, QuietHours};
use splat_i18n::t;

/// All the page shows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Settings {
    pub(crate) central: CentralSettings,
    pub(crate) sources: CentralSources,
    pub(crate) operators: Operators,
}

impl Settings {
    /// Whether controls drawn for `self` show `now`, too: times that changed stand in the control the user changed
    /// them with.
    pub(crate) fn shows(&self, now: &Settings) -> bool {
        let mut with = self.clone();
        if with.central.quiet.is_some() && now.central.quiet.is_some() {
            with.central.quiet = now.central.quiet;
        }
        with == *now
    }
}

/// A change of one control.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Edit {
    Operator(Operator),
    Projects(Reach),
    Project(String, bool),
    Services(Reach),
    Service(String, bool),
    Quiet(Option<QuietHours>),
    QuietFrom(Moment),
    QuietTo(Moment),
    Keep(u32),
}

impl Edit {
    /// What it asks of a server that has `settings`, as one change may follow another before the page shows it.
    pub(crate) fn call(self, settings: &Settings) -> Call {
        match self {
            Edit::Operator(operator) => Call::ChooseOperator { operator },
            Edit::Projects(reach) => Call::ChooseProjects {
                projects: reach.turned(&settings.central),
            },
            Edit::Project(project, on) => Call::ChooseProjects {
                projects: switched(&settings.central, &project, on),
            },
            Edit::Services(reach) => Call::ChooseConnections {
                connections: services_turned(reach, &settings.sources),
            },
            Edit::Service(connection, on) => Call::ChooseConnections {
                connections: service_switched(&settings.sources, &connection, on),
            },
            Edit::Quiet(hours) => Call::KeepQuiet { hours },
            Edit::QuietFrom(from) => Call::KeepQuiet {
                hours: settings.central.quiet.map(|hours| QuietHours { from, ..hours }),
            },
            Edit::QuietTo(to) => Call::KeepQuiet {
                hours: settings.central.quiet.map(|hours| QuietHours { to, ..hours }),
            },
            Edit::Keep(days) => Call::KeepTalk { days },
        }
    }
}

/// What keeps an agent of the menu from answering, or from doing so with its sign-in, a line each.
pub(crate) fn agent_notes(operators: &Operators) -> Vec<String> {
    let offered = Offered::of(operators, None);
    let notes = offered.agents.into_iter().filter_map(|agent| {
        let none = (!agent.can).then(|| t("Kein eingerichtetes Modell passt zu diesem Agenten.").to_owned());
        Some(format!("{}: {}", agent.name, agent.refused.or(none)?))
    });
    notes.collect()
}

#[cfg(test)]
mod tests {
    use ide_central::wire::{VisibleConnections, VisibleProjects};

    use super::*;
    use crate::hub_model::demo::pages::Sample;

    #[test]
    fn a_change_goes_by_what_the_server_has_when_it_leaves() {
        let mut settings = Sample::new(1_000_000).settings();
        let first = settings.sources.choices[0].connection.clone();
        let second = settings.sources.choices[1].connection.clone();
        settings.sources.connections = VisibleConnections::Only {
            connections: vec![first.clone(), second.clone()],
        };
        let off = |settings: &Settings, connection: &str| {
            let Call::ChooseConnections { connections } = Edit::Service(connection.into(), false).call(settings) else {
                panic!("another call")
            };
            connections
        };
        settings.sources.connections = off(&settings, &first);
        assert_eq!(
            off(&settings, &second),
            VisibleConnections::Only {
                connections: Vec::new()
            },
            "of two switched off at once neither comes back"
        );
        let Call::ChooseProjects { projects } = Edit::Projects(Reach::All).call(&settings) else {
            panic!("another call")
        };
        assert_eq!(projects, VisibleProjects::All { except: Vec::new() });
    }

    #[test]
    fn a_new_time_leaves_the_other_one_and_the_page_as_it_is() {
        let settings = Sample::new(1_000_000).settings();
        let Call::KeepQuiet { hours: Some(hours) } = Edit::QuietFrom(Moment::of(21, 30)).call(&settings) else {
            panic!("another call")
        };
        assert_eq!((hours.from, hours.to), (Moment::of(21, 30), Moment::of(7, 0)));
        let mut later = settings.clone();
        later.central.quiet = Some(hours);
        assert!(settings.shows(&later));
        later.central.quiet = None;
        assert!(!settings.shows(&later), "the times go");
    }

    #[test]
    fn an_agent_that_cannot_answer_says_why() {
        let notes = agent_notes(&Sample::new(1_000_000).operators);
        assert_eq!(notes.len(), 1, "{notes:?}");
    }
}
