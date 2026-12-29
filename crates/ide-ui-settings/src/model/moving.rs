//! Where the central workspace of the user's servers is, and the steps by which it moves to another one (E639, E650).

use ide_peering::wire::{ArrivalStage, CentralHere, CentralLeaves, CentralPlace, Project, Servers};
use splat_i18n::{t, tf};

use super::links::Place;
use super::named::{Named, Ways};

/// The key of a server as in [`Place::key`].
pub type Key = Option<String>;

/// What a button of the box does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deed {
    /// Opens the sheet: for a new move, one that runs or one that broke off.
    Move,
    /// Has the one at this server work again.
    Back(Key),
    /// Keeps the one at `keep`, so those at `others` give theirs up.
    Keep { keep: Named, others: Vec<Key> },
    /// Begins one at this server: that which arrived there, or a new one.
    Begin { at: Key, arrived: bool },
    /// Deletes the old copies at this server.
    DropOld(Key),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub deed: Deed,
    pub title: String,
}

/// What the box says and offers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Standing {
    pub lines: Vec<String>,
    /// Of the old copies.
    pub old: Vec<String>,
    /// What the user has to know as something went wrong.
    pub problem: Option<String>,
    pub offers: Vec<Offer>,
}

/// A place whose server tells of its central workspace.
pub(super) type Known<'a> = (&'a Place, &'a Servers, &'a CentralPlace);

pub(super) fn known(places: &[Place]) -> Vec<Known<'_>> {
    let known = places
        .iter()
        .filter_map(|place| Some((place, place.told.as_ref().ok()?, place.central.as_ref()?)));
    known.collect()
}

/// The server `id` as the page names it.
pub(super) fn name_of(places: &[Place], id: &str) -> Named {
    let told = || {
        places
            .iter()
            .filter_map(|place| Some((place, place.told.as_ref().ok()?)))
    };
    let own = told()
        .find(|(_, told)| told.server == id)
        .map(|(place, _)| place.named());
    let known = || {
        let mut known = told().flat_map(|(_, told)| &told.known);
        known
            .find(|known| known.server == id)
            .map(|known| Named::Server(known.name.clone()))
    };
    own.or_else(known)
        .unwrap_or_else(|| Named::Server(id.chars().take(8).collect()))
}

fn is_connected(told: &Servers, other: &str) -> bool {
    told.known.iter().any(|known| known.server == other)
}

/// Whether the one here works or would if the user switched it on.
pub(super) fn counts(place: &CentralPlace) -> Option<&CentralHere> {
    let gives_way = |here: &&CentralHere| !here.used && !place.others.is_empty();
    place
        .here
        .as_ref()
        .filter(|here| place.leaves.is_none() && !gives_way(here))
}

/// What the page says of the central workspaces at `places`; nothing where no server tells of any. `time` words a time.
pub fn standing(places: &[Place], time: &dyn Fn(u64) -> String) -> Option<Standing> {
    let known = known(places);
    if !known.iter().any(|(.., central)| central.can) {
        return None;
    }
    let mut standing = Standing::default();
    let clashing: Vec<_> = (known.iter())
        .copied()
        .filter(|(.., central)| !central.others.is_empty() && counts(central).is_some_and(|here| here.on && here.used))
        .collect();
    for at in &known {
        let holds = clashing.iter().any(|(other, ..)| other.key == at.0.key);
        standing.lines.extend(works(*at, holds));
        standing.leaves(places, *at);
        standing.arrived(*at);
        standing.old(*at, time);
    }
    let is_new = !known.iter().any(|(.., central)| central.leaves.is_some());
    if !clashing.is_empty() {
        standing.clash(&clashing);
    } else if is_new && plan(places).is_some() {
        standing.offer(Deed::Move, t("Zentrale umziehen …").to_owned());
    }
    if known.iter().all(|(.., central)| is_none(central)) {
        standing.none(&known);
    }
    Some(standing)
}

/// Whether the one at `place` works, if it has one that counts; `holds` where it clashes with another.
fn works((place, _, central): Known<'_>, holds: bool) -> Option<String> {
    let here = counts(central)?;
    let at = place.named();
    Some(if holds {
        at.say(t("Die Zentrale auf diesem Mac hält an."), |name| {
            tf("Die Zentrale auf {} hält an.", &[name])
        })
    } else if here.on {
        at.say(t("Die Zentrale arbeitet auf diesem Mac."), |name| {
            tf("Die Zentrale arbeitet auf {}.", &[name])
        })
    } else {
        at.say(t("Die Zentrale auf diesem Mac ist ausgeschaltet."), |name| {
            tf("Die Zentrale auf {} ist ausgeschaltet.", &[name])
        })
    })
}

fn moves(from: &Named, to: &Named) -> String {
    let ways = Ways {
        from_mac: |to: &str| tf("Die Zentrale zieht von diesem Mac zu {} um.", &[to]),
        to_mac: |from: &str| tf("Die Zentrale zieht von {} zu diesem Mac um.", &[from]),
        between: |from: &str, to: &str| tf("Die Zentrale zieht von {} zu {} um.", &[from, to]),
    };
    ways.say(from, to)
}

pub(super) fn broke_off(from: &Named, to: &Named) -> String {
    let ways = Ways {
        from_mac: |to: &str| {
            tf(
                "Der Umzug von diesem Mac zu {} ist unterbrochen. Bis du entscheidest, arbeitet keine der beiden.",
                &[to],
            )
        },
        to_mac: |from: &str| {
            tf(
                "Der Umzug von {} zu diesem Mac ist unterbrochen. Bis du entscheidest, arbeitet keine der beiden.",
                &[from],
            )
        },
        between: |from: &str, to: &str| {
            tf(
                "Der Umzug von {} zu {} ist unterbrochen. Bis du entscheidest, arbeitet keine der beiden.",
                &[from, to],
            )
        },
    };
    ways.say(from, to)
}

/// That it was handed over from `from` and has not begun at `to` yet.
pub fn on_its_way(from: &Named, to: &Named) -> String {
    let ways = Ways {
        from_mac: |to: &str| {
            tf(
                "Die Zentrale ist auf dem Weg von diesem Mac zu {}. Sie beginnt dort, sobald beide einander erreichen.",
                &[to],
            )
        },
        to_mac: |from: &str| {
            tf(
                "Die Zentrale ist auf dem Weg von {} zu diesem Mac. Sie beginnt hier, sobald beide einander erreichen.",
                &[from],
            )
        },
        between: |from: &str, to: &str| {
            tf(
                "Die Zentrale ist auf dem Weg von {} zu {}. Sie beginnt dort, sobald beide einander erreichen.",
                &[from, to],
            )
        },
    };
    ways.say(from, to)
}

/// Whether `central` neither is one nor belongs to a move.
fn is_none(central: &CentralPlace) -> bool {
    let is_apart = central.arrives.is_none() && central.others.is_empty();
    let has_left = central.went.as_ref().is_none_or(|went| went.told);
    central.here.is_none() && central.leaves.is_none() && is_apart && has_left
}

impl Standing {
    fn offer(&mut self, deed: Deed, title: String) {
        self.offers.push(Offer { deed, title });
    }

    /// The one that is on its way from here, or was handed over.
    fn leaves(&mut self, places: &[Place], (place, _, central): Known<'_>) {
        if let Some(leaves) = &central.leaves {
            let (from, to) = (place.named(), name_of(places, &leaves.to));
            if leaves.runs {
                self.lines.push(moves(&from, &to));
                self.offer(Deed::Move, t("Fortschritt zeigen …").to_owned());
            } else {
                self.lines.push(broke_off(&from, &to));
                self.problem.clone_from(&leaves.problem);
                let back = from.say(t("Auf diesem Mac weiterarbeiten"), |name| {
                    tf("Auf {} weiterarbeiten", &[name])
                });
                self.offer(Deed::Back(place.key.clone()), back);
                if plan(places).is_some() {
                    self.offer(Deed::Move, t("Umzug fortsetzen …").to_owned());
                }
            }
        }
        if let Some(went) = central.went.as_ref().filter(|went| !went.told) {
            self.lines.push(on_its_way(&place.named(), &name_of(places, &went.to)));
        }
    }

    /// One that is whole while the server it came from is no longer connected.
    fn arrived(&mut self, (place, told, central): Known<'_>) {
        let is_left_alone = (central.arrives.as_ref())
            .is_some_and(|arrives| arrives.stage == ArrivalStage::Whole && !is_connected(told, &arrives.from));
        if !is_left_alone {
            return;
        }
        let at = place.named();
        self.lines.push(at.say(
            t("Auf diesem Mac ist eine Zentrale vollständig angekommen. Der Server, von dem sie kam, ist nicht mehr verbunden."),
            |name| {
                tf(
                    "Auf {} ist eine Zentrale vollständig angekommen. Der Server, von dem sie kam, ist nicht mehr verbunden.",
                    &[name],
                )
            },
        ));
        let deed = Deed::Begin {
            at: place.key.clone(),
            arrived: true,
        };
        self.offer(
            deed,
            at.say(t("Auf diesem Mac beginnen …"), |name| {
                tf("Auf {} beginnen …", &[name])
            }),
        );
        self.offer(
            Deed::Back(place.key.clone()),
            at.say(t("Auf diesem Mac verwerfen"), |name| tf("Auf {} verwerfen", &[name])),
        );
    }

    fn old(&mut self, (place, _, central): Known<'_>, time: &dyn Fn(u64) -> String) {
        let Some(until) = central.old_until else { return };
        let (at, until) = (place.named(), time(until));
        let on_the_mac = tf(
            "Auf diesem Mac liegt bis {} eine alte Kopie, die nicht mehr arbeitet.",
            &[&until],
        );
        self.old.push(at.say(&on_the_mac, |name| {
            tf(
                "Auf {} liegt bis {} eine alte Kopie, die nicht mehr arbeitet.",
                &[name, &until],
            )
        }));
        let title = at.say(t("Alte Kopie auf diesem Mac löschen …"), |name| {
            tf("Alte Kopie auf {} löschen …", &[name])
        });
        self.offer(Deed::DropOld(place.key.clone()), title);
    }

    fn clash(&mut self, clashing: &[Known<'_>]) {
        self.problem = Some(
            t("Zwei verbundene Server haben eine eigene Zentrale. Beide halten an, bis du entscheidest, welche bleibt. Die andere wird zur alten Kopie und nach 30 Tagen gelöscht.")
                .to_owned(),
        );
        for (place, told, _) in clashing {
            let others = clashing.iter().filter(|(_, other, _)| other.server != told.server);
            let deed = Deed::Keep {
                keep: place.named(),
                others: others.map(|(place, ..)| place.key.clone()).collect(),
            };
            let title = (place.named()).say(t("Die auf diesem Mac behalten …"), |name| {
                tf("Die auf {} behalten …", &[name])
            });
            self.offer(deed, title);
        }
    }

    fn none(&mut self, known: &[Known<'_>]) {
        let words = t("Keiner deiner Server hat eine Zentrale.");
        self.lines.insert(0, words.to_owned());
        for (place, ..) in known.iter().filter(|(.., central)| central.can) {
            let deed = Deed::Begin {
                at: place.key.clone(),
                arrived: false,
            };
            let title = (place.named()).say(t("Neue Zentrale auf diesem Mac beginnen"), |name| {
                tf("Neue Zentrale auf {} beginnen", &[name])
            });
            self.offer(deed, title);
        }
    }
}

/// A server the central workspace can move to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub key: Key,
    pub id: String,
    pub name: String,
    pub mac: bool,
    pub projects: Vec<Project>,
}

impl Target {
    pub fn named(&self) -> Named {
        Named::new(self.key.as_deref(), &self.name)
    }
}

/// A move the user can begin or go on with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub from: Key,
    pub from_id: String,
    pub from_name: String,
    pub from_mac: bool,
    pub here: CentralHere,
    /// The Macs first.
    pub targets: Vec<Target>,
    /// One that began already.
    pub begun: Option<CentralLeaves>,
}

impl Plan {
    pub fn from_named(&self) -> Named {
        Named::new(self.from.as_deref(), &self.from_name)
    }
}

/// The move that `places` allow: from the one server whose central workspace works, or is on its way, to those it is
/// connected with and where the app is signed in too.
pub fn plan(places: &[Place]) -> Option<Plan> {
    let known = known(places);
    let leaves = known.iter().find(|(.., central)| central.leaves.is_some());
    let works = || {
        let mut works = known.iter().filter(|(.., central)| counts(central).is_some());
        let used = |known: &&Known<'_>| counts(known.2).is_some_and(|here| here.used);
        let first = works.clone().find(used).or_else(|| works.next())?;
        first.2.others.is_empty().then_some(first)
    };
    let (place, told, central) = leaves.or_else(works)?;
    let here = central.here.clone()?;
    let begun = central.leaves.clone();
    let fits = |other: &&Known<'_>| {
        let (_, target, at) = other;
        let is_free = at.can && !counts(at).is_some_and(|here| here.used);
        let is_it = begun.as_ref().is_none_or(|begun| begun.to == target.server);
        is_free && is_it && is_connected(told, &target.server) && is_connected(target, &told.server)
    };
    let mut targets: Vec<Target> = (known.iter().filter(fits))
        .map(|(place, told, _)| Target {
            key: place.key.clone(),
            id: told.server.clone(),
            name: place.name.clone(),
            mac: told.mac,
            projects: told.projects.clone(),
        })
        .collect();
    targets.sort_by_key(|target| !target.mac);
    (!targets.is_empty()).then(|| Plan {
        from: place.key.clone(),
        from_id: told.server.clone(),
        from_name: place.name.clone(),
        from_mac: told.mac,
        here,
        targets,
        begun,
    })
}

/// The steps of the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Target,
    /// What will be missing.
    Losses,
    Projects,
    Progress,
}

impl Step {
    pub fn next(self) -> Step {
        match self {
            Step::Target => Step::Losses,
            Step::Losses => Step::Projects,
            Step::Projects | Step::Progress => Step::Progress,
        }
    }

    /// None where nothing before it can be changed any more.
    pub fn back(self) -> Option<Step> {
        match self {
            Step::Losses => Some(Step::Target),
            Step::Projects => Some(Step::Losses),
            Step::Target | Step::Progress => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Step::Target => t("Zentrale umziehen"),
            Step::Losses => t("Was sich ändert"),
            Step::Projects => t("Sichtbare Projekte"),
            Step::Progress => t("Umzug"),
        }
    }
}

/// What to know of `target` before the user chooses it.
pub fn advice(target: &Target) -> String {
    if target.mac {
        return target.named().say(
            t("Auf diesem Mac liegt der Inhalt versiegelt, mit einem Schlüssel im Schlüsselbund."),
            |name| {
                tf(
                    "Auf {} liegt der Inhalt versiegelt, mit einem Schlüssel im Schlüsselbund.",
                    &[name],
                )
            },
        );
    }
    tf(
        "Auf {} liegt der Inhalt der Zentrale offen: Wer auf diesen Rechner zugreift, kann ihn lesen, auch andere Programme und Agenten dort. Empfohlen ist ein Mac, außer {} ist ein Rechner nur für dich.",
        &[&target.name, &target.name],
    )
}

/// What the user reads before anything stops, each part with its heading.
pub fn losses(plan: &Plan, target: &Target) -> Vec<(&'static str, Vec<String>)> {
    let here = &plan.here;
    let mut missing = Vec::new();
    if plan.from_mac && !target.mac {
        missing.push(
            t("Kalender, Erinnerungen, Kontakte und Nachrichten deines Macs. Auf Linux gibt es sie nicht.").to_owned(),
        );
        missing.push(t("Der Schutz des Inhalts durch den Schlüsselbund. Er liegt dort offen.").to_owned());
    } else if plan.from_mac {
        missing.push(
            t("Der Zugriff auf Kalender, Erinnerungen, Kontakte und Nachrichten, bis du ihn dort erlaubst.").to_owned(),
        );
    }
    let mut lapses = Vec::new();
    if here.works {
        lapses.push(t("Der Agent der Zentrale arbeitet gerade und wird angehalten.").to_owned());
    }
    match here.cards {
        0 => {}
        1 => lapses.push(t("1 offene Karte verfällt.").to_owned()),
        cards => lapses.push(tf("{} offene Karten verfallen.", &[&cards.to_string()])),
    }
    if plan.from_mac {
        lapses.push(t("Antworten auf Chats, die noch nicht gesendet sind, verfallen.").to_owned());
    }
    let mut anew = vec![
        t("Agent und Modell, Verbindungen und Ordner der Zentrale.").to_owned(),
        t("Berichte: Lies und speichere jeden einmal, bevor er wieder läuft.").to_owned(),
    ];
    if here.drafts > 0 {
        anew.push(t("Entwürfe kommen als Text mit. Senden lassen sie sich erst, wenn der Agent sie für eine Verbindung dieses Servers neu schreibt.").to_owned());
    }
    let stays = plan.from_named().say(
        t("Threads, Automationen der Projekte und Zugangsdaten bleiben auf diesem Mac. Eine alte Kopie der Zentrale liegt hier noch 30 Tage, wenn du sie nicht vorher löschst."),
        |name| {
            tf(
                "Threads, Automationen der Projekte und Zugangsdaten bleiben auf {}. Eine alte Kopie der Zentrale liegt dort noch 30 Tage, wenn du sie nicht vorher löschst.",
                &[name],
            )
        },
    );
    let comes = tf(
        "Anweisungen, Notizen, Verlauf, Entwürfe mit Anhängen, Erinnerungen und Einstellungen ({}).",
        &[&size(here.bytes)],
    );
    let parts = [
        (t("Kommt mit"), vec![comes]),
        (t("Fehlt danach"), missing),
        (t("Endet mit dem Umzug"), lapses),
        (t("Legst du dort neu fest"), anew),
        (t("Bleibt hier"), vec![stays]),
    ];
    parts.into_iter().filter(|(_, lines)| !lines.is_empty()).collect()
}

/// `bytes` as the user reads them.
pub fn size(bytes: u64) -> String {
    const MEGA: u64 = 1024 * 1024;
    if bytes < MEGA {
        t("unter 1 MB").to_owned()
    } else {
        tf("{} MB", &[&bytes.div_ceil(MEGA).to_string()])
    }
}

/// How the move `id` stands, by what its old server says.
#[derive(Debug, Clone, PartialEq)]
pub enum Course {
    /// How much of it is there, between 0 and 1; none while the old one still comes to rest.
    Runs(Option<f64>),
    /// It broke off, for this reason, and nothing works until the user goes on or back.
    Broken(String),
    /// Handed over, and the new server has not begun yet.
    Waits,
    Done,
    /// The user went back, here or elsewhere.
    Over,
}

pub fn course(place: &CentralPlace, id: &str) -> Course {
    if let Some(leaves) = place.leaves.as_ref().filter(|leaves| leaves.id == id) {
        if !leaves.runs {
            let why = leaves.problem.clone();
            return Course::Broken(why.unwrap_or_else(|| t("Der Server wurde währenddessen beendet.").to_owned()));
        }
        #[expect(clippy::cast_precision_loss, reason = "a share for a bar")]
        let share = |bytes: u64| (leaves.sent as f64 / bytes.max(1) as f64).clamp(0.0, 1.0);
        return Course::Runs(leaves.bytes.map(share));
    }
    match place.went.as_ref().filter(|went| went.id == id) {
        Some(went) if went.told => Course::Done,
        Some(_) => Course::Waits,
        None => Course::Over,
    }
}

#[cfg(test)]
mod tests;
