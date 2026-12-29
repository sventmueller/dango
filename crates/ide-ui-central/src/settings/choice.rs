//! Which projects and services the user lets the central workspace see and how long it keeps the conversation, as the
//! page's controls change it, without AppKit.

use ide_central::wire::{CentralSettings, CentralSources, VisibleConnections, VisibleProjects};
use splat_i18n::{t, tf};

/// The entries of the page's menu, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reach {
    All,
    Only,
}

impl Reach {
    pub(super) const BOTH: [Reach; 2] = [Reach::All, Reach::Only];

    pub(super) fn of(settings: &CentralSettings) -> Reach {
        match settings.visible {
            VisibleProjects::All { .. } => Reach::All,
            VisibleProjects::Only { .. } => Reach::Only,
        }
    }

    pub(super) fn place(self) -> usize {
        Reach::BOTH.iter().position(|one| *one == self).unwrap_or(0)
    }

    /// What the menu turned to this entry asks for: all without exceptions, or those visible now and none to come.
    pub(super) fn turned(self, settings: &CentralSettings) -> VisibleProjects {
        match self {
            Reach::All => VisibleProjects::All { except: Vec::new() },
            Reach::Only => VisibleProjects::Only {
                projects: (settings.choices.iter())
                    .filter(|choice| choice.visible)
                    .map(|choice| choice.workspace.clone())
                    .collect(),
            },
        }
    }
}

/// What the switch of `project` turned to `on` asks for.
pub(super) fn switched(settings: &CentralSettings, project: &str, on: bool) -> VisibleProjects {
    let with = |ids: &[String], has: bool| {
        let others = ids.iter().filter(|id| *id != project).cloned();
        others.chain(has.then(|| project.to_owned())).collect()
    };
    match &settings.visible {
        VisibleProjects::All { except } => VisibleProjects::All {
            except: with(except, !on),
        },
        VisibleProjects::Only { projects } => VisibleProjects::Only {
            projects: with(projects, on),
        },
    }
}

/// The place of what the central agent may read of the connected services in the menu of [`Reach`].
pub(super) fn reach_of(sources: &CentralSources) -> Reach {
    match sources.connections {
        VisibleConnections::All { .. } => Reach::All,
        VisibleConnections::Only { .. } => Reach::Only,
    }
}

/// What the menu of the services turned to `reach` asks for.
pub(super) fn services_turned(reach: Reach, sources: &CentralSources) -> VisibleConnections {
    match reach {
        Reach::All => VisibleConnections::All { except: Vec::new() },
        Reach::Only => VisibleConnections::Only {
            connections: (sources.choices.iter())
                .filter(|choice| choice.visible)
                .map(|choice| choice.connection.clone())
                .collect(),
        },
    }
}

/// What the switch of the service `connection` turned to `on` asks for.
pub(super) fn service_switched(sources: &CentralSources, connection: &str, on: bool) -> VisibleConnections {
    let with = |ids: &[String], has: bool| {
        let others = ids.iter().filter(|id| *id != connection).cloned();
        others.chain(has.then(|| connection.to_owned())).collect()
    };
    match &sources.connections {
        VisibleConnections::All { except } => VisibleConnections::All {
            except: with(except, !on),
        },
        VisibleConnections::Only { connections } => VisibleConnections::Only {
            connections: with(connections, on),
        },
    }
}

/// How many days the conversation may be kept, as the menu offers it; `days`, what is kept now, is always among them.
pub(super) fn terms(days: u32) -> Vec<u32> {
    let mut terms = vec![30, 90, 365, 1095];
    if !terms.contains(&days) {
        terms.push(days);
        terms.sort_unstable();
    }
    terms
}

pub(super) fn term_title(days: u32) -> String {
    match days {
        365 => t("1 Jahr").to_owned(),
        1095 => tf("{} Jahre", &["3"]),
        1 => t("1 Tag").to_owned(),
        _ => tf("{} Tage", &[&days.to_string()]),
    }
}

#[cfg(test)]
mod tests {
    use ide_central::wire::{ConnectionChoice, ProjectChoice};

    use super::*;

    fn settings(visible: VisibleProjects) -> CentralSettings {
        let choice = |id: &str, visible| ProjectChoice {
            workspace: id.into(),
            name: id.into(),
            path: format!("~/{id}"),
            visible,
            barred: false,
        };
        CentralSettings {
            central: "c".into(),
            on: true,
            visible,
            choices: vec![choice("a", true), choice("b", false)],
            quiet: None,
        }
    }

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn a_project_switched_off_is_an_exception_or_leaves_the_choice() {
        let all = settings(VisibleProjects::All { except: ids(&["b"]) });
        assert_eq!(
            switched(&all, "a", false),
            VisibleProjects::All {
                except: ids(&["b", "a"])
            }
        );
        assert_eq!(switched(&all, "b", true), VisibleProjects::All { except: ids(&[]) });
        let only = settings(VisibleProjects::Only { projects: ids(&["a"]) });
        assert_eq!(
            switched(&only, "a", false),
            VisibleProjects::Only { projects: ids(&[]) }
        );
        assert_eq!(
            switched(&only, "b", true),
            VisibleProjects::Only {
                projects: ids(&["a", "b"])
            }
        );
    }

    #[test]
    fn a_choice_begins_with_what_is_visible_and_all_has_no_exceptions() {
        let all = settings(VisibleProjects::All { except: ids(&["b"]) });
        assert_eq!(
            Reach::Only.turned(&all),
            VisibleProjects::Only { projects: ids(&["a"]) }
        );
        let only = settings(Reach::Only.turned(&all));
        assert_eq!((Reach::of(&all), Reach::of(&only)), (Reach::All, Reach::Only));
        assert_eq!(Reach::All.turned(&only), VisibleProjects::All { except: ids(&[]) });
        assert_eq!(Reach::Only.place(), 1);
    }

    #[test]
    fn a_service_is_let_in_or_left_out_as_a_project_is() {
        let choice = |id: &str, visible| ConnectionChoice {
            connection: id.into(),
            name: id.into(),
            visible,
        };
        let sources = CentralSources {
            connections: VisibleConnections::Only {
                connections: vec!["a".into()],
            },
            choices: vec![choice("a", true), choice("b", false)],
            ..CentralSources::default()
        };
        let only = |ids: &[&str]| VisibleConnections::Only {
            connections: ids.iter().map(|id| (*id).to_owned()).collect(),
        };
        assert_eq!(service_switched(&sources, "b", true), only(&["a", "b"]));
        assert_eq!(service_switched(&sources, "a", false), only(&[]));
        assert_eq!(services_turned(Reach::Only, &sources), only(&["a"]));
        let all = CentralSources {
            connections: services_turned(Reach::All, &sources),
            ..sources
        };
        assert_eq!(reach_of(&all), Reach::All);
        let except = VisibleConnections::All {
            except: vec!["b".into()],
        };
        assert_eq!(service_switched(&all, "b", false), except);
    }

    #[test]
    fn the_time_kept_now_is_always_offered() {
        assert_eq!(terms(365), [30, 90, 365, 1095]);
        assert_eq!(terms(60), [30, 60, 90, 365, 1095]);
        assert_eq!(term_title(60), tf("{} Tage", &["60"]));
    }
}
