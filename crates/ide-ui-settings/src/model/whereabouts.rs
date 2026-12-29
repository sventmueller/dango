//! Which of the servers the app is signed in at has the central workspace that its views show (E639), and what they say
//! in its place where it is out of reach, under way or there twice.

use ide_peering::wire::{CentralHere, CentralPlace, Servers};
use splat_i18n::{t, tf};

use super::links::Place;
use super::moving::{Key, Known, broke_off, counts, known, name_of};
use super::named::{Named, Ways};

/// Where the central workspace is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Whereabouts {
    /// No server told yet.
    #[default]
    Unknown,
    /// At a server the app knows, whether or not that answers now.
    At {
        key: Key,
        name: Named,
    },
    /// At one the app is not signed in at.
    Elsewhere {
        name: Named,
        mac: bool,
    },
    /// Between two servers, so that none works; `runs` where that ends by itself.
    Moves {
        from: Named,
        to: Named,
        runs: bool,
    },
    /// Two servers have one of their own; `linked` ones know of each other, and both hold.
    Twice {
        names: [Named; 2],
        linked: bool,
    },
    Nowhere,
}

/// What the app knows beside what each server told last.
pub struct Contacts<'a> {
    /// The server of the app that others know by this id, told or not.
    pub key_of: &'a dyn Fn(&str) -> Option<Key>,
    /// Whether the server answers, so that what it told is so.
    pub is_joined: &'a dyn Fn(&Key) -> bool,
}

/// Whether the one here works, or would if the user switched it on.
fn active(central: &CentralPlace) -> Option<&CentralHere> {
    counts(central).filter(|_| central.others.is_empty())
}

fn is_mac(known: &[Known<'_>], id: &str) -> bool {
    let of_others = known.iter().flat_map(|(_, told, _)| &told.known);
    of_others.into_iter().any(|other| other.server == id && other.mac)
}

fn at(place: &Place) -> Whereabouts {
    Whereabouts::At {
        key: place.key.clone(),
        name: place.named(),
    }
}

/// Finds it by what the servers at `places` told last.
pub fn find(places: &[Place], contacts: &Contacts<'_>) -> Whereabouts {
    let known = known(places);
    if let Some(twice) = clash(places, &known) {
        return twice;
    }
    let is_outrun = |here: &CentralHere| {
        let later = |other: &CentralHere| other.mark.id == here.mark.id && other.mark.number > here.mark.number;
        known.iter().filter_map(|(.., central)| active(central)).any(later)
    };
    let leaving = known.iter().find_map(|(place, _, central)| {
        let leaves = central.leaves.as_ref()?;
        let is_over = central.here.as_ref().is_some_and(is_outrun);
        (!is_over).then_some((place, leaves))
    });
    if let Some((place, leaves)) = leaving {
        return Whereabouts::Moves {
            from: place.named(),
            to: name_of(places, &leaves.to),
            runs: leaves.runs,
        };
    }
    let works: Vec<(&Place, &CentralHere)> = (known.iter())
        .filter_map(|(place, _, central)| Some((*place, active(central)?)))
        .filter(|(_, here)| !is_outrun(here))
        .collect();
    let mut busy = works.iter().filter(|(_, here)| here.on && here.used);
    if let (Some((one, a)), Some((other, b))) = (busy.next(), busy.next())
        && a.mark.id != b.mark.id
    {
        return Whereabouts::Twice {
            names: [one.named(), other.named()],
            linked: false,
        };
    }
    let best = (works.iter()).max_by_key(|(place, here)| (here.on && here.used, here.used, place.key.is_none()));
    if let Some((place, _)) = best {
        return at(place);
    }
    gone(places, &known, contacts)
}

/// The two that hold as each knows of the other.
fn clash(places: &[Place], known: &[Known<'_>]) -> Option<Whereabouts> {
    let (place, told, central) = known.iter().find(|(.., central)| {
        let holds = counts(central).is_some_and(|here| here.on && here.used);
        holds && !central.others.is_empty()
    })?;
    let other = central.others.iter().find(|other| **other != told.server)?;
    Some(Whereabouts::Twice {
        names: [place.named(), name_of(places, other)],
        linked: true,
    })
}

/// Where none of the servers has it: where it went by the last word of any of them.
fn gone(places: &[Place], known: &[Known<'_>], contacts: &Contacts<'_>) -> Whereabouts {
    let went = known
        .iter()
        .filter_map(|(place, _, central)| Some((*place, central.went.as_ref()?)))
        .max_by_key(|(_, went)| went.at);
    // One that holds nothing gives way to that of another server.
    let claims = || {
        let mut claims = known.iter().filter(|(.., central)| central.here.is_some());
        claims.find_map(|(.., central)| central.others.first())
    };
    let Some(id) = went.map(|(_, went)| &went.to).or_else(claims) else {
        let own = places.iter().find(|place| place.key.is_none());
        return match own {
            Some(own) if own.told.is_err() => Whereabouts::Unknown,
            // It says itself what it has, or why it has none.
            Some(own) if own.central.is_none() => at(own),
            _ => Whereabouts::Nowhere,
        };
    };
    let key = (contacts.key_of)(id);
    let begins = |(from, went): (&Place, &ide_peering::wire::CentralWent)| {
        let is_to_begin = !went.told && !went.id.is_empty();
        // What the two say comes one after the other.
        let is_behind = key.as_ref().is_some_and(contacts.is_joined);
        (is_to_begin || is_behind).then(|| Whereabouts::Moves {
            from: from.named(),
            to: name_of(places, id),
            runs: true,
        })
    };
    if let Some(moves) = went.and_then(begins) {
        return moves;
    }
    match key.and_then(|key| places.iter().find(|place| place.key == key)) {
        Some(place) => at(place),
        None => Whereabouts::Elsewhere {
            name: name_of(places, id),
            mac: is_mac(known, id),
        },
    }
}

impl Whereabouts {
    /// The server the views ask.
    pub fn key(&self) -> Option<&Key> {
        match self {
            Whereabouts::At { key, .. } => Some(key),
            _ => None,
        }
    }

    /// Whether one is known that the app cannot ask now.
    pub fn is_apart(&self) -> bool {
        matches!(
            self,
            Whereabouts::Elsewhere { .. } | Whereabouts::Moves { .. } | Whereabouts::Twice { .. }
        )
    }
}

/// How the app stands with the server that has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Contact {
    Joined,
    Joins,
    /// Not reached, for this reason where the user can do something about it.
    Lost(Option<String>),
}

/// What the views say in place of the central workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Away {
    /// The name of an SF Symbol.
    pub symbol: &'static str,
    pub title: String,
    /// None where this Mac's own server is away, of which each view says in its own words what comes back.
    pub text: Option<String>,
    /// Whether the settings of the servers are where the user can change it.
    pub leads: bool,
}

const LOST: &str = "bolt.horizontal.circle";
const MOVES: &str = "arrow.left.arrow.right";
const HOLDS: &str = "exclamationmark.triangle";

/// What the views say of a central workspace that is at `whereabouts`, none where it can be asked or nobody knows yet.
pub fn away(whereabouts: &Whereabouts, contact: Contact) -> Option<Away> {
    let away = |symbol, title: String, text: String, leads| {
        Some(Away {
            symbol,
            title,
            text: Some(text),
            leads,
        })
    };
    match whereabouts {
        Whereabouts::Unknown => None,
        Whereabouts::At { name, .. } => match (name, contact) {
            (_, Contact::Joined) => None,
            (Named::ThisMac, _) => Some(Away {
                symbol: LOST,
                title: t("Server nicht erreichbar").to_owned(),
                text: None,
                leads: false,
            }),
            (Named::Server(name), Contact::Joins) => away(
                LOST,
                tf("Verbindung mit {} wird aufgebaut", &[name]),
                tf("Die Zentrale arbeitet auf {}.", &[name]),
                false,
            ),
            (Named::Server(name), Contact::Lost(why)) => {
                let works = tf(
                    "Die Zentrale arbeitet auf {}. Sobald dieser Server wieder erreichbar ist, geht es hier weiter.",
                    &[name],
                );
                let text = why.map_or_else(|| works.clone(), |why| format!("{works} {why}"));
                away(LOST, tf("{} ist nicht erreichbar", &[name]), text, false)
            }
        },
        Whereabouts::Elsewhere { name, mac } => {
            let name = name.shown();
            let text = if *mac {
                t("Die Zentrale eines anderen Macs zeigt nur die App dort. Öffne sie auf jenem Mac oder lass sie unter „Server“ umziehen.").to_owned()
            } else {
                tf("Diese App ist nicht mit {} verbunden. Füge den Server in der Liste der Arbeitsbereiche hinzu, dann erscheint die Zentrale hier.", &[&name])
            };
            away(LOST, tf("Die Zentrale arbeitet auf {}", &[&name]), text, true)
        }
        Whereabouts::Moves { from, to, runs: true } => away(
            MOVES,
            t("Die Zentrale zieht um").to_owned(),
            moves_from(from, to),
            true,
        ),
        Whereabouts::Moves { from, to, runs: false } => away(
            MOVES,
            t("Umzug unterbrochen").to_owned(),
            broke_off(from, to),
            true,
        ),
        Whereabouts::Twice { names: [one, other], linked } => {
            let text = if *linked { both_hold(one, other) } else { both_work(one, other) };
            away(HOLDS, t("Zwei Zentralen").to_owned(), text, true)
        }
        Whereabouts::Nowhere => away(
            LOST,
            t("Keine Zentrale").to_owned(),
            t("Keiner deiner Server hat eine Zentrale. Unter „Server“ setzt du einen Umzug fort oder beginnst eine neue.").to_owned(),
            true,
        ),
    }
}

fn moves_from(from: &Named, to: &Named) -> String {
    let ways = Ways {
        from_mac: |to: &str| {
            tf(
                "Sie zieht von diesem Mac zu {} um und nimmt nichts an, bis sie dort beginnt.",
                &[to],
            )
        },
        to_mac: |from: &str| {
            tf(
                "Sie zieht von {} zu diesem Mac um und nimmt nichts an, bis sie hier beginnt.",
                &[from],
            )
        },
        between: |from: &str, to: &str| {
            tf(
                "Sie zieht von {} zu {} um und nimmt nichts an, bis sie dort beginnt.",
                &[from, to],
            )
        },
    };
    ways.say(from, to)
}

/// Of two servers that know of each other and each have a central workspace.
fn both_hold(one: &Named, other: &Named) -> String {
    let with_mac = |name: &str| {
        tf(
            "Auf diesem Mac und auf {} gibt es je eine eigene Zentrale. Beide halten an, bis du unter „Server“ entscheidest, welche bleibt.",
            &[name],
        )
    };
    let ways = Ways {
        from_mac: with_mac,
        to_mac: with_mac,
        between: |one: &str, other: &str| {
            tf(
                "Auf {} und auf {} gibt es je eine eigene Zentrale. Beide halten an, bis du unter „Server“ entscheidest, welche bleibt.",
                &[one, other],
            )
        },
    };
    ways.say(one, other)
}

/// Of two servers that do not know of each other.
fn both_work(one: &Named, other: &Named) -> String {
    let with_mac = |name: &str| {
        tf(
            "Auf diesem Mac und auf {} arbeitet je eine eigene Zentrale. Verbinde die beiden Server unter „Server“ und entscheide dort, welche bleibt.",
            &[name],
        )
    };
    let ways = Ways {
        from_mac: with_mac,
        to_mac: with_mac,
        between: |one: &str, other: &str| {
            tf(
                "Auf {} und auf {} arbeitet je eine eigene Zentrale. Verbinde die beiden Server unter „Server“ und entscheide dort, welche bleibt.",
                &[one, other],
            )
        },
    };
    ways.say(one, other)
}

/// What a server told of itself and the central workspace.
pub type Told = (Servers, Option<CentralPlace>);

#[cfg(test)]
mod tests;
