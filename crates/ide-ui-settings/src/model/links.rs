//! The servers the app is signed in at as the Server page tells which of them are connected with each other (E634,
//! E635): what each says of the others put together into pairs with their two directions.

use ide_peering::wire::{
    CentralPlace, Condition, Contact, Invitation, Known, Project, ProjectState, Right, ServerGrant, Servers,
    SharedState,
};
use splat_i18n::{t, tf};

use super::named::Named;

/// The rights in the order the page lists them.
pub const RIGHTS: [Right; 4] = [Right::State, Right::Work, Right::Orders, Right::Connectors];

/// A server the app is signed in at.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// Its key among the added servers, none for this Mac's.
    pub key: Option<String>,
    /// As the app calls it.
    pub name: String,
    pub told: Result<Servers, Untold>,
    /// Its central workspace; none where it knows of none.
    pub central: Option<CentralPlace>,
}

impl Place {
    pub fn named(&self) -> Named {
        Named::new(self.key.as_deref(), &self.name)
    }
}

/// Why a server says nothing of others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Untold {
    /// It is of a version from before servers connect.
    TooOld,
    /// For this reason, in the user's words.
    Because(String),
}

/// One of the two servers of a pair.
#[derive(Debug, Clone, PartialEq)]
pub struct Side {
    /// The id the servers know each other by.
    pub id: String,
    pub name: String,
    pub mac: bool,
    /// Its key as in [`Place::key`], none where the app is not signed in at it.
    pub place: Option<Option<String>>,
    /// The projects it can let others see.
    pub projects: Vec<Project>,
    /// The rights it can grant.
    pub rights: Vec<Right>,
    /// What it lets the other one do and saw of it last; none where it does not know the other.
    pub other: Option<Known>,
}

impl Side {
    pub fn named(&self) -> Named {
        if self.place == Some(None) {
            Named::ThisMac
        } else {
            Named::Server(self.name.clone())
        }
    }

    /// Whether the user can change here what the other one may do on it.
    pub fn is_ours(&self) -> bool {
        self.place.is_some() && self.other.is_some()
    }

    fn grants(&self) -> &[ServerGrant] {
        self.other.as_ref().map_or(&[], |other| &other.allowed)
    }

    pub fn allows(&self, project: &str, right: &Right) -> bool {
        (self.grants().iter()).any(|grant| grant.project == project && grant.rights.contains(right))
    }

    pub fn allows_any(&self, right: &Right) -> bool {
        self.grants().iter().any(|grant| grant.rights.contains(right))
    }

    /// What the other one may do once `right` in `project` is `on`.
    pub fn with(&self, project: &str, right: &Right, on: bool) -> Vec<ServerGrant> {
        let mut grants = self.grants().to_vec();
        match grants.iter_mut().find(|grant| grant.project == project) {
            Some(grant) => {
                grant.rights.retain(|known| !goes_with(known, right));
                if on {
                    grant.rights.push(right.clone());
                }
            }
            None if on => grants.push(ServerGrant {
                project: project.to_owned(),
                rights: vec![right.clone()],
            }),
            None => {}
        }
        grants.retain(|grant| !grant.rights.is_empty());
        grants
    }

    /// What the other one may do once it has `right` nowhere.
    pub fn without(&self, right: &Right) -> Vec<ServerGrant> {
        let mut grants = self.grants().to_vec();
        for grant in &mut grants {
            grant.rights.retain(|known| !goes_with(known, right));
        }
        grants.retain(|grant| !grant.rights.is_empty());
        grants
    }

    /// The projects `right` can be allowed in.
    pub fn projects_for(&self, right: &Right) -> Vec<&Project> {
        let is_open = |project: &&Project| *right != Right::Orders || self.allows(&project.project, &Right::Work);
        self.projects.iter().filter(is_open).collect()
    }

    /// Why `right` cannot be switched on here now; none where it can.
    pub fn withholds(&self, right: &Right) -> Option<String> {
        if !self.rights.contains(right) {
            return Some(match right {
                Right::Work | Right::Orders => self.named().say(
                    t(
                        "Auf diesem Mac noch ausgeschaltet: Erst muss sich „Arbeit geben“ in Richtung Linux-Server zwei Wochen bewähren.",
                    ),
                    |name| {
                        tf(
                            "Auf {} noch ausgeschaltet: Erst muss sich „Arbeit geben“ in Richtung Linux-Server zwei Wochen bewähren.",
                            &[name],
                        )
                    },
                ),
                _ => self.named().say(t("Dieser Mac kann das noch nicht erlauben."), |name| {
                    tf("{} kann das noch nicht erlauben.", &[name])
                }),
            });
        }
        (*right == Right::Orders && !self.allows_any(&Right::Work))
            .then(|| t("Setzt „Arbeit geben“ voraus.").to_owned())
    }

    /// What this one saw of the other last.
    pub fn saw(&self) -> Option<&SharedState> {
        self.other.as_ref()?.state.as_ref()
    }
}

/// Whether `known` goes when `right` is taken away: orders without a question are nothing without the right to give work.
fn goes_with(known: &Right, right: &Right) -> bool {
    known == right || (*right == Right::Work && *known == Right::Orders)
}

/// Two connected servers.
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    pub sides: [Side; 2],
}

impl Pair {
    pub fn title(&self) -> String {
        let [one, other] = &self.sides;
        tf("{} und {}", &[&one.name, &other.name])
    }

    /// Stays while the pair does.
    pub fn id(&self) -> (String, String) {
        let [one, other] = &self.sides;
        (one.id.clone(), other.id.clone())
    }

    /// How the two stand and when either last reached the other. One that is connected knows best; otherwise the one
    /// that knows more than that the other is away.
    pub fn contact(&self) -> (Contact, Option<u64>) {
        let known = || self.sides.iter().filter_map(|side| side.other.as_ref());
        let rank = |contact: &Contact| match contact {
            Contact::Connected => 0,
            Contact::Ended => 1,
            Contact::Outdated => 2,
            Contact::Lapsed => 3,
            Contact::Away => 4,
            Contact::Unknown => 5,
        };
        let contact = known().map(|known| known.contact).min_by_key(rank).unwrap_or_default();
        // The one that was disconnected only learns of it when it asks.
        let is_onesided = self
            .sides
            .iter()
            .any(|side| side.place.is_some() && side.other.is_none());
        let contact = if is_onesided { Contact::Ended } else { contact };
        (contact, known().filter_map(|known| known.seen).max())
    }
}

/// Whether `a` stands before `b`: this Mac, then the added servers as the app lists them, then the rest.
fn rank(places: &[Place], id: &str) -> usize {
    let is_it = |place: &Place| place.told.as_ref().is_ok_and(|told| told.server == id);
    places.iter().position(is_it).unwrap_or(places.len())
}

/// The connected servers, each two once.
pub fn pairs(places: &[Place]) -> Vec<Pair> {
    let mut pairs: Vec<Pair> = Vec::new();
    for told in places.iter().filter_map(|place| place.told.as_ref().ok()) {
        for known in &told.known {
            let mut ids = [told.server.as_str(), known.server.as_str()];
            ids.sort_by_key(|id| (rank(places, id), (*id).to_owned()));
            let is_listed = |pair: &Pair| pair.sides.each_ref().map(|side| side.id.as_str()) == ids;
            if !pairs.iter().any(is_listed) {
                let [one, other] = ids;
                pairs.push(Pair {
                    sides: [side(places, one, other, known), side(places, other, one, known)],
                });
            }
        }
    }
    pairs
}

/// The server `id` beside `other`; `known` is what the one that listed the pair says of the one it knows.
fn side(places: &[Place], id: &str, other: &str, known: &Known) -> Side {
    let found = places.iter().find_map(|place| {
        let told = place.told.as_ref().ok()?;
        (told.server == id).then_some((place, told))
    });
    match found {
        Some((place, told)) => Side {
            id: id.to_owned(),
            name: place.name.clone(),
            mac: told.mac,
            place: Some(place.key.clone()),
            projects: told.projects.clone(),
            rights: told.rights.clone(),
            other: told.known.iter().find(|known| known.server == other).cloned(),
        },
        None => Side {
            id: id.to_owned(),
            name: known.name.clone(),
            mac: known.mac,
            place: None,
            projects: Vec::new(),
            rights: Vec::new(),
            other: None,
        },
    }
}

/// The places that can be connected with another one.
pub fn ready(places: &[Place]) -> Vec<(&Place, &Servers)> {
    let told = places
        .iter()
        .filter_map(|place| Some((place, place.told.as_ref().ok()?)));
    told.collect()
}

/// The servers of `ready` that `one` can be connected with, by their places in it.
pub fn partners(ready: &[(&Place, &Servers)], one: usize) -> Vec<usize> {
    let Some((_, asked)) = ready.get(one) else {
        return Vec::new();
    };
    let is_known = |other: &Servers| {
        let of = |told: &Servers, id: &str| told.known.iter().any(|known| known.server == id);
        of(asked, &other.server) && of(other, &asked.server)
    };
    (ready.iter().enumerate())
        .filter(|(place, (_, other))| *place != one && other.server != asked.server && !is_known(other))
        .map(|(place, _)| place)
        .collect()
}

/// The first of `ready` that has a server to connect with, and that one.
pub fn first_partners(ready: &[(&Place, &Servers)]) -> Option<(usize, usize)> {
    (0..ready.len()).find_map(|one| Some((one, *partners(ready, one).first()?)))
}

/// Whether *Stand sehen* is on from the start for `asker` at `asked`: a Linux server sees nothing of a Mac until the
/// user says so.
pub fn preselected(asker: &Servers, asked: &Servers) -> bool {
    asker.mac || !asked.mac
}

/// What the user chose for a new connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Introduction {
    /// The two servers by their keys.
    pub places: [Option<String>; 2],
    /// What the other one may do at each.
    pub allowed: [Vec<ServerGrant>; 2],
}

/// The call that connects the server which gave `own` with the one which gave `other`.
pub fn link_call(own: &Invitation, other: &Invitation, allowed: Vec<ServerGrant>) -> ide_peering::wire::Call {
    ide_peering::wire::Call::Link {
        own: own.public.clone(),
        server: other.clone(),
        allowed,
    }
}

/// The name and the explanation of `right`.
pub fn right_words(right: &Right) -> (&'static str, &'static str) {
    match right {
        Right::Work => (
            t("Arbeit geben"),
            t("Aufträge und Agenten im Projekt starten lassen. Du siehst jede Anweisung vorher im vollen Wortlaut."),
        ),
        Right::Orders => (
            t("Aufträge von Automationen ohne Rückfrage"),
            t("Nur Einzelaufträge in abgeschotteter Umgebung, ohne verbundene Dienste und höchstens fünf am Tag."),
        ),
        Right::Connectors => (
            t("Konnektoren nutzen"),
            t(
                "Dienste nutzen, die auf dem anderen Server verbunden sind. Der andere Server fragt dich, bevor etwas geschieht.",
            ),
        ),
        Right::State | Right::Unknown(_) => (
            t("Stand sehen"),
            t("Titel, Zustand, Anzahl und Zeiten. Nie Inhalte, Dateien oder Terminals."),
        ),
    }
}

/// The words for a contact and when it last was one, where that says something.
pub fn contact_words(contact: Contact, seen: Option<u64>, time: &dyn Fn(u64) -> String) -> String {
    let words = match contact {
        Contact::Connected => return t("Verbunden").to_owned(),
        Contact::Away => t("Nicht erreichbar"),
        Contact::Ended => t("Vom anderen Server getrennt"),
        Contact::Outdated => t("Der andere Server ist zu alt. Aktualisiere ihn."),
        Contact::Lapsed => t("Abgelaufen. Trenne und verbinde die Server neu."),
        Contact::Unknown => t("Noch kein Kontakt"),
    };
    match seen {
        Some(seen) if contact != Contact::Unknown => tf("{} · zuletzt {}", &[words, &time(seen)]),
        _ => words.to_owned(),
    }
}

/// What `state` says of each project, one line each.
pub fn state_lines(state: &SharedState) -> Vec<String> {
    state.projects.iter().map(project_line).collect()
}

fn project_line(project: &ProjectState) -> String {
    let planned = (project.entries.iter())
        .filter(|entry| entry.condition == Condition::Planned)
        .count();
    let mut parts = Vec::new();
    if project.waiting > 0 {
        parts.push(tf("{} wartend", &[&project.waiting.to_string()]));
    }
    if project.running > 0 {
        parts.push(tf("{} laufend", &[&project.running.to_string()]));
    }
    if planned > 0 {
        parts.push(tf("{} geplant", &[&planned.to_string()]));
    }
    if parts.is_empty() {
        parts.push(t("nichts offen").to_owned());
    }
    format!("{}: {}", project.title, parts.join(", "))
}

#[cfg(test)]
mod tests {
    use ide_peering::wire::SharedEntry;

    use super::*;

    fn known(server: &str, contact: Contact) -> Known {
        Known {
            server: server.into(),
            name: format!("{server} by itself"),
            mac: false,
            allowed: Vec::new(),
            contact,
            seen: Some(5),
            state: None,
        }
    }

    fn place(key: Option<&str>, id: &str, knows: Vec<Known>) -> Place {
        Place {
            key: key.map(str::to_owned),
            name: key.unwrap_or("This Mac").to_owned(),
            told: Ok(Servers {
                server: id.into(),
                mac: key.is_none(),
                rights: vec![Right::State],
                known: knows,
                ..Servers::default()
            }),
            central: None,
        }
    }

    #[test]
    fn two_servers_that_know_each_other_are_one_pair_with_this_mac_first() {
        let places = [
            place(None, "z", vec![known("a", Contact::Away)]),
            place(
                Some("evo"),
                "a",
                vec![known("z", Contact::Connected), known("b", Contact::Away)],
            ),
        ];
        let pairs = pairs(&places);
        let names: Vec<_> = pairs
            .iter()
            .map(|pair| pair.sides.each_ref().map(|side| side.name.as_str()))
            .collect();
        assert_eq!(names, [["This Mac", "evo"], ["evo", "b by itself"]]);
        assert_eq!(pairs[0].contact(), (Contact::Connected, Some(5)));
        assert!(pairs[0].sides.iter().all(Side::is_ours));
        assert!(!pairs[1].sides[1].is_ours(), "the app is not signed in there");
        assert_eq!(pairs[1].contact().0, Contact::Away);
    }

    #[test]
    fn a_pair_that_one_side_parted_from_says_so_and_can_be_connected_again() {
        let places = [
            place(None, "z", vec![known("a", Contact::Away)]),
            place(Some("evo"), "a", Vec::new()),
        ];
        let pair = pairs(&places).remove(0);
        assert_eq!(pair.contact().0, Contact::Ended);
        assert!(pair.sides[0].is_ours() && !pair.sides[1].is_ours());
        assert_eq!(first_partners(&ready(&places)), Some((0, 1)));
    }

    #[test]
    fn a_server_is_offered_to_those_it_is_not_connected_with() {
        let too_old = Place {
            told: Err(Untold::TooOld),
            ..place(Some("old"), "o", Vec::new())
        };
        let places = [
            place(None, "z", vec![known("a", Contact::Connected)]),
            too_old,
            place(Some("evo"), "a", vec![known("z", Contact::Connected)]),
            place(Some("nas"), "n", Vec::new()),
        ];
        let ready = ready(&places);
        assert_eq!(ready.len(), 3, "an older server is not offered");
        assert_eq!(partners(&ready, 0), [2]);
        assert_eq!(partners(&ready, 2), [0, 1]);
        assert_eq!(first_partners(&ready[..2]), None);
    }

    #[test]
    fn a_right_is_changed_in_one_project_and_the_others_stay() {
        let mut other = known("a", Contact::Connected);
        other.allowed = vec![ServerGrant {
            project: "p".into(),
            rights: vec![Right::State, Right::Work],
        }];
        let places = [place(None, "z", vec![other])];
        let side = &pairs(&places)[0].sides[0];
        assert!(side.allows("p", &Right::State) && side.allows_any(&Right::Work));
        assert!(!side.allows("q", &Right::State));
        let more = side.with("q", &Right::State, true);
        assert_eq!(more.len(), 2);
        assert_eq!(side.with("p", &Right::State, false)[0].rights, [Right::Work]);
        assert_eq!(side.without(&Right::State)[0].rights, [Right::Work]);
        assert_eq!(side.with("p", &Right::State, true).len(), 1);
    }

    #[test]
    fn orders_without_a_question_come_and_go_with_the_right_to_give_work() {
        let project = |id: &str| Project {
            project: id.into(),
            name: id.into(),
        };
        let mut other = known("a", Contact::Connected);
        other.allowed = vec![ServerGrant {
            project: "p".into(),
            rights: vec![Right::State, Right::Work, Right::Orders],
        }];
        let mut places = [place(None, "z", vec![other])];
        if let Ok(told) = &mut places[0].told {
            told.projects = vec![project("p"), project("q")];
            told.rights = ide_peering::rights::grantable(true, true);
        }
        let mut side = pairs(&places)[0].sides[0].clone();
        assert_eq!(side.withholds(&Right::Orders), None);
        assert_eq!(side.projects_for(&Right::Orders), [&project("p")]);
        assert_eq!(side.projects_for(&Right::Work).len(), 2);
        let without = side.with("p", &Right::Work, false);
        assert_eq!(without[0].rights, [Right::State]);
        assert_eq!(side.without(&Right::Work), without);
        side.other.as_mut().unwrap().allowed = without;
        assert!(side.withholds(&Right::Orders).unwrap().contains("Arbeit geben"));

        side.rights = ide_peering::rights::grantable(true, false);
        for right in [Right::Work, Right::Orders] {
            assert!(side.withholds(&right).unwrap().contains("zwei Wochen"));
        }
        assert_eq!(side.withholds(&Right::Connectors), None);
    }

    #[test]
    fn only_a_linux_server_sees_nothing_of_a_mac_from_the_start() {
        let of = |mac| Servers {
            mac,
            ..Servers::default()
        };
        assert!(!preselected(&of(false), &of(true)));
        for (asker, asked) in [(true, true), (true, false), (false, false)] {
            assert!(preselected(&of(asker), &of(asked)));
        }
    }

    #[test]
    fn the_words_name_the_time_and_the_counts() {
        let time = |seconds: u64| format!("at {seconds}");
        assert_eq!(contact_words(Contact::Connected, Some(7), &time), t("Verbunden"));
        assert!(contact_words(Contact::Away, Some(7), &time).contains("at 7"));
        assert!(!contact_words(Contact::Unknown, Some(7), &time).contains("at 7"));
        let entry = SharedEntry {
            title: "Nightly".into(),
            condition: Condition::Planned,
            time: Some(9),
        };
        let state = SharedState {
            projects: vec![
                ProjectState {
                    title: "shop".into(),
                    waiting: 1,
                    running: 0,
                    entries: vec![entry],
                },
                ProjectState {
                    title: "blog".into(),
                    ..ProjectState::default()
                },
            ],
            ..SharedState::default()
        };
        let lines = state_lines(&state);
        assert_eq!(
            lines[0],
            format!("shop: {}, {}", tf("{} wartend", &["1"]), tf("{} geplant", &["1"]))
        );
        assert_eq!(lines[1], format!("blog: {}", t("nichts offen")));
    }
}
