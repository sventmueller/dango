//! The self-test's hooks of the connected servers: servers that exist only in this process, as the test has no second
//! one and must not touch the user's.

use std::cell::RefCell;
use std::rc::Rc;

use ide_core::explain::Explained;
use ide_peering::rights::{SHIPS_UNWATCHED_WORK, grantable};
use ide_peering::wire::{
    ArrivalStage, CentralArrives, CentralHere, CentralLeaves, CentralMark, CentralPlace, CentralStep, CentralWent,
    Condition, Contact, Known, Project, ProjectState, ServerGrant, Servers, SharedEntry, SharedState,
};
use objc2::DefinedClass;

use super::LinksSection;
use crate::host::{LinksHost, Told, ToldPlace};
use crate::model::links::{Introduction, Place, Untold};

/// When the servers of the test say they last saw each other.
const SEEN: u64 = 1_798_000_000;

/// A connection that broke, as the servers of the test say it.
const BROKE: &str = "linux-1 ist nicht mehr erreichbar.";
const BYTES: u64 = 24 * 1024 * 1024;
const MOVE: &str = "move";

struct StandIn(RefCell<Vec<Place>>);

fn server(key: Option<&str>, name: &str, projects: &[&str]) -> Place {
    let projects = projects.iter().map(|project| Project {
        project: format!("{name}/{project}"),
        name: (*project).to_owned(),
    });
    Place {
        key: key.map(str::to_owned),
        name: name.to_owned(),
        central: Some(CentralPlace {
            can: true,
            here: key.is_none().then(|| CentralHere {
                mark: CentralMark {
                    id: "central".into(),
                    number: 1,
                },
                on: true,
                used: true,
                bytes: BYTES,
                cards: 2,
                drafts: 1,
                works: true,
            }),
            ..CentralPlace::default()
        }),
        told: Ok(Servers {
            server: name.to_owned(),
            name: name.to_owned(),
            mac: key.is_none(),
            rights: grantable(key.is_none(), SHIPS_UNWATCHED_WORK),
            projects: projects.collect(),
            known: Vec::new(),
        }),
    }
}

fn shown_of(asked: &Servers, allowed: &[ServerGrant]) -> Option<SharedState> {
    let is_allowed = |project: &&Project| allowed.iter().any(|grant| grant.project == project.project);
    let projects = asked.projects.iter().filter(is_allowed).map(|project| ProjectState {
        title: project.name.clone(),
        waiting: 1,
        running: 2,
        entries: vec![SharedEntry {
            title: "Nightly".into(),
            condition: Condition::Planned,
            time: Some(SEEN),
        }],
    });
    (!allowed.is_empty()).then(|| SharedState {
        at: SEEN,
        central: None,
        projects: projects.collect(),
    })
}

impl StandIn {
    fn told<R>(&self, key: Option<&str>, change: impl FnOnce(&mut Servers) -> R) -> Option<R> {
        let mut places = self.0.borrow_mut();
        let place = places.iter_mut().find(|place| place.key.as_deref() == key)?;
        place.told.as_mut().ok().map(change)
    }
}

/// Lets a move at the server it leaves come a piece further each time it is asked for: it breaks once half way, and the
/// other server begins only after it was handed over.
fn advance(central: &mut CentralPlace) {
    let Some(leaves) = &mut central.leaves else {
        if let Some(went) = &mut central.went {
            went.told = true;
        }
        return;
    };
    if !leaves.runs {
        return;
    }
    match (leaves.bytes, leaves.sent) {
        (None, _) => leaves.bytes = Some(BYTES),
        (Some(_), 0) => leaves.sent = BYTES / 2,
        // One that goes on has said why it broke before.
        (Some(_), sent) if sent < BYTES && leaves.problem.is_none() => {
            leaves.runs = false;
            leaves.problem = Some(BROKE.to_owned());
        }
        _ => {
            central.went = Some(CentralWent {
                id: leaves.id.clone(),
                to: leaves.to.clone(),
                at: SEEN,
                told: false,
            });
            central.here = None;
            central.leaves = None;
            central.old_until = Some(SEEN + 30 * 24 * 3600);
        }
    }
}

impl StandIn {
    fn step(&self, key: Option<&str>, step: CentralStep) -> Option<CentralPlace> {
        let mut places = self.0.borrow_mut();
        let central = places
            .iter_mut()
            .find(|place| place.key.as_deref() == key)?
            .central
            .as_mut()?;
        match step {
            CentralStep::Look {} => advance(central),
            CentralStep::Await { from, .. } => {
                central.arrives = Some(CentralArrives {
                    id: MOVE.into(),
                    from,
                    stage: ArrivalStage::Awaited,
                });
            }
            CentralStep::Move { to, id } => {
                let before = central.leaves.take().unwrap_or_default();
                central.leaves = Some(CentralLeaves {
                    id,
                    to,
                    runs: true,
                    ..before
                });
            }
            CentralStep::Stop {} => {
                central.leaves = None;
                central.arrives = None;
            }
            CentralStep::GiveUp {} => central.here = None,
            CentralStep::Begin { .. } => {}
            CentralStep::DropOld {} => central.old_until = None,
        }
        let answer = central.clone();
        let has_begun = answer.went.as_ref().filter(|went| went.told);
        if let Some(went) = has_begun {
            for place in places.iter_mut() {
                let is_it = place.told.as_ref().is_ok_and(|told| told.server == went.to);
                if let Some(central) = place.central.as_mut().filter(|_| is_it) {
                    central.arrives = None;
                    central.here = Some(CentralHere {
                        on: true,
                        used: true,
                        bytes: BYTES,
                        ..CentralHere::default()
                    });
                }
            }
        }
        Some(answer)
    }
}

impl LinksHost for StandIn {
    fn central_step(&self, place: Option<&str>, step: CentralStep, then: ToldPlace) {
        let stands = self.step(place, step);
        then(stands.ok_or_else(|| Explained("no such server".into())));
    }

    fn read_links(&self, then: Box<dyn FnOnce(Vec<Place>)>) {
        then(self.0.borrow().clone());
    }

    fn introduce_servers(&self, introduction: Introduction, then: Told) {
        let Introduction { places, allowed } = introduction;
        let [one, other] = places
            .each_ref()
            .map(|key| self.told(key.as_deref(), |told| told.clone()));
        let (Some(one), Some(other)) = (one, other) else {
            return then(Err(Explained("no such server".into())));
        };
        for (at, met, sees) in [(0, &other, 1), (1, &one, 0)] {
            let known = Known {
                server: met.server.clone(),
                name: met.name.clone(),
                mac: met.mac,
                allowed: allowed[at].clone(),
                contact: Contact::Connected,
                seen: Some(SEEN),
                state: shown_of(met, &allowed[sees]),
            };
            self.told(places[at].as_deref(), |told| told.known.push(known));
        }
        then(Ok(()));
    }

    fn allow_server(&self, place: Option<&str>, server: &str, allowed: Vec<ServerGrant>, then: Told) {
        self.told(place, |told| {
            for known in told.known.iter_mut().filter(|known| known.server == server) {
                known.allowed.clone_from(&allowed);
            }
        });
        then(Ok(()));
    }

    fn part_servers(&self, ends: Vec<(Option<String>, String)>, then: Told) {
        for (place, server) in ends {
            self.told(place.as_deref(), |told| {
                told.known.retain(|known| known.server != server)
            });
        }
        then(Ok(()));
    }
}

/// Puts a Mac, two Linux servers and one of an older version in place of the user's servers.
pub(crate) fn stand_in(section: &LinksSection, mac: &str) {
    let old = Place {
        told: Err(Untold::TooOld),
        central: None,
        ..server(Some("old"), "nas", &[])
    };
    let places = vec![
        server(None, mac, &["shop", "blog", "diary"]),
        server(Some("one"), "linux-1", &["backend"]),
        server(Some("two"), "linux-2", &["reports"]),
        old,
    ];
    let _ = section.ivars().stand_in.set(Box::new(StandIn(RefCell::new(places))));
    // What the real servers were asked as the page opened is of no use any more.
    section.ivars().acted.set(section.ivars().acted.get() + 1);
    section.ivars().reads.set(false);
    section.read();
}

/// What `asker` may do at `asked`, by the projects' names, as the server that is asked keeps it.
pub(crate) fn allowed(section: &LinksSection, asked: &str, asker: &str) -> Vec<String> {
    let shown = section.ivars().shown.borrow();
    let mut told = shown
        .places
        .iter()
        .flatten()
        .filter_map(|place| place.told.as_ref().ok());
    let Some(asked) = told.find(|told| told.server == asked) else {
        return Vec::new();
    };
    let known = asked.known.iter().filter(|known| known.server == asker);
    let grants = known.flat_map(|known| &known.allowed);
    let name = |grant: &ServerGrant| {
        let project = asked.projects.iter().find(|project| project.project == grant.project)?;
        Some(project.name.clone())
    };
    grants.filter_map(name).collect()
}

/// Which servers have a central workspace that works now, by their names, as they themselves say.
pub(crate) fn centrals(section: &LinksSection) -> Vec<String> {
    let works = |place: &&Place| {
        let central = place.central.as_ref();
        central.is_some_and(|central| central.leaves.is_none() && central.here.as_ref().is_some_and(|here| here.on))
    };
    let found = Rc::new(RefCell::new(Vec::new()));
    let taken = Rc::clone(&found);
    section.with_host(|host| {
        host.read_links(Box::new(move |places| {
            let names = places.iter().filter(works).map(|place| place.name.clone());
            taken.borrow_mut().extend(names);
        }));
    });
    found.take()
}
