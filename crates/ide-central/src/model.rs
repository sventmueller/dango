//! What the app shows of the overview, without AppKit: the pinned row above its workspaces, the three groups, and what
//! stands in their place while there are none.

pub mod card;
pub mod draft;
pub mod memory;
pub mod operator;
pub mod talk;
pub mod tasks;
mod time;

use splat_i18n::{t, tf};

pub use time::{When, Written};

use crate::wire::{CentralOverview, EntryPlace, NextEntry, RunningEntry, RunningKind, WaitingEntry, WaitsFor};

/// The SF Symbol of the central workspace: of its row, its tab and its page in the settings.
pub const SYMBOL: &str = "tray";

/// The row that stands above the workspaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CentralRow {
    pub label: &'static str,
    /// How many entries wait for the user.
    pub waiting: usize,
    /// The name of an SF Symbol.
    pub symbol: &'static str,
    /// What VoiceOver reads after the label; empty where nothing waits.
    pub spoken: String,
}

impl CentralRow {
    /// The row while the server is away: it stays, but says no number that may be wrong by now.
    pub fn away() -> CentralRow {
        CentralRow {
            label: t("Zentrale"),
            waiting: 0,
            symbol: SYMBOL,
            spoken: String::new(),
        }
    }

    /// The row of `overview`; none while the workspace is switched off.
    pub fn of(overview: &CentralOverview) -> Option<CentralRow> {
        let waiting = overview.waiting.len();
        overview.on.then(|| CentralRow {
            label: t("Zentrale"),
            waiting,
            symbol: SYMBOL,
            spoken: if waiting == 0 {
                String::new()
            } else {
                tf("{} warten auf dich", &[&waiting.to_string()])
            },
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GroupKind {
    Waiting,
    Running,
    Next,
    /// Tasks alone have it: the overview counts what failed among what waits.
    Failed,
    /// Tasks that are through or rest.
    Rest,
}

impl GroupKind {
    pub fn title(self) -> &'static str {
        match self {
            GroupKind::Waiting => t("Wartet auf dich"),
            GroupKind::Running => t("Läuft"),
            GroupKind::Next => t("Als Nächstes"),
            GroupKind::Failed => t("Fehlgeschlagen"),
            GroupKind::Rest => t("Fertig oder geschlossen"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub kind: GroupKind,
    pub lines: Vec<Line>,
}

/// How urgent a line looks; only a failure is red.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Asks,
    Tells,
    Fails,
    Works,
    Quiet,
}

/// What the button at the end of a line offers; a line without one opens with a double click or Return.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    Look,
    Open,
}

impl Offer {
    pub fn title(self) -> &'static str {
        match self {
            Offer::Look => t("Ansehen"),
            Offer::Open => t("Öffnen"),
        }
    }
}

/// An entry as a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Stays while the entry does, so a selection outlives a refresh.
    pub id: String,
    /// The name of an SF Symbol.
    pub symbol: &'static str,
    /// What it wants or is, in words.
    pub state: String,
    pub tone: Tone,
    pub title: String,
    pub project: String,
    /// What there is to say beyond the line, for its tooltip; may be empty.
    pub detail: String,
    pub when: Option<When>,
    pub offer: Option<Offer>,
    /// What a click opens.
    pub place: EntryPlace,
}

impl Line {
    /// Whether it is about a project's pipeline, which its place does not say.
    pub fn is_pipeline(&self) -> bool {
        self.id.starts_with("ci:")
    }

    /// The second line: project, state and time, the time as `written` writes one in the user's format.
    pub fn below(&self, now: u64, written: impl Fn(u64) -> Written) -> String {
        let when = self.when.map(|when| when.words(now, written));
        let parts = [Some(self.project.clone()), Some(self.state.clone()), when];
        let said: Vec<String> = parts.into_iter().flatten().filter(|part| !part.is_empty()).collect();
        said.join(" · ")
    }
}

/// What the workspace's fixed tab shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    /// The server is away, so nobody knows what waits.
    Unreachable,
    /// The user chose no project it may look into.
    NoProjects,
    /// Nothing waits, runs or comes next.
    Empty,
    Groups(Vec<Group>),
}

impl Page {
    /// The page of `overview`, none while the server is away; `named` names an agent by its id.
    pub fn of(overview: Option<&CentralOverview>, named: impl Fn(&str) -> String) -> Page {
        let Some(overview) = overview else {
            return Page::Unreachable;
        };
        let groups = groups(overview, &named);
        if !groups.is_empty() {
            Page::Groups(groups)
        } else if overview.projects == 0 {
            Page::NoProjects
        } else {
            Page::Empty
        }
    }
}

/// The groups of `overview` that hold something, in the order they stand.
fn groups(overview: &CentralOverview, named: &dyn Fn(&str) -> String) -> Vec<Group> {
    let source = |place: &EntryPlace, agent: Option<&String>| source(place, agent, named);
    [
        (
            GroupKind::Waiting,
            overview.waiting.iter().map(|entry| waiting(entry, &source)).collect(),
        ),
        (
            GroupKind::Running,
            overview.running.iter().map(|entry| running(entry, &source)).collect(),
        ),
        (GroupKind::Next, overview.next.iter().map(next).collect::<Vec<Line>>()),
    ]
    .into_iter()
    .filter(|(_, lines)| !lines.is_empty())
    .map(|(kind, lines)| Group { kind, lines })
    .collect()
}

type Named<'a> = dyn Fn(&EntryPlace, Option<&String>) -> String + 'a;

/// What an entry comes from: an automation, an order, an agent, else the project's pipelines.
fn source(place: &EntryPlace, agent: Option<&String>, named: &dyn Fn(&str) -> String) -> String {
    match agent {
        _ if place.automation.is_some() => t("Automation").to_owned(),
        _ if place.order.is_some() => t("Auftrag").to_owned(),
        Some(agent) => named(agent),
        None if place.tab.is_some() || place.thread.is_some() => t("Terminal").to_owned(),
        None => t("CI").to_owned(),
    }
}

fn waiting(entry: &WaitingEntry, source: &Named<'_>) -> Line {
    let (symbol, state, tone) = match entry.why {
        WaitsFor::Question => ("questionmark.bubble", t("Rückfrage"), Tone::Asks),
        WaitsFor::Approval => ("hand.raised", t("Freigabe"), Tone::Asks),
        WaitsFor::Acceptance => ("checkmark.seal", t("Abnahme"), Tone::Asks),
        WaitsFor::Finding => ("checkmark.seal", t("Befund"), Tone::Tells),
        WaitsFor::Failure => ("exclamationmark.triangle", "", Tone::Fails),
        WaitsFor::SignIn => ("person.badge.key", t("Anmeldung nötig"), Tone::Asks),
        WaitsFor::Unclear => ("questionmark.circle", t("Unklar"), Tone::Asks),
        WaitsFor::Draft => ("envelope", t("Entwurf"), Tone::Asks),
        WaitsFor::Unknown => ("bell", t("Wartet auf dich"), Tone::Asks),
    };
    let failed = entry.why == WaitsFor::Failure;
    let is_run = entry.place.automation.is_some();
    Line {
        id: entry.id.clone(),
        symbol,
        state: if failed {
            source(&entry.place, entry.agent.as_ref())
        } else {
            state.to_owned()
        },
        tone,
        title: if failed {
            tf("{} fehlgeschlagen", &[&entry.title])
        } else {
            entry.title.clone()
        },
        project: entry.place.project.clone(),
        detail: entry.detail.clone(),
        when: entry.since.map(|since| match failed && is_run {
            true => When::At(since),
            false => When::Ago(since),
        }),
        offer: Some(Offer::Look),
        place: entry.place.clone(),
    }
}

fn running(entry: &RunningEntry, source: &Named<'_>) -> Line {
    let (symbol, state) = match entry.what {
        RunningKind::Thread => ("sparkles", source(&entry.place, entry.agent.as_ref())),
        RunningKind::Order => ("hammer", t("Auftrag").to_owned()),
        RunningKind::Automation => ("clock.arrow.2.circlepath", t("Automation").to_owned()),
        RunningKind::Unknown => ("play.circle", t("Läuft").to_owned()),
    };
    Line {
        id: entry.id.clone(),
        symbol,
        state,
        tone: Tone::Works,
        title: entry.title.clone(),
        project: entry.place.project.clone(),
        detail: entry.detail.clone(),
        when: entry.since.map(When::Since),
        offer: Some(Offer::Open),
        place: entry.place.clone(),
    }
}

fn next(entry: &NextEntry) -> Line {
    let (symbol, state) = if entry.place.reminder {
        ("bell", t("Erinnerung"))
    } else {
        ("clock", t("Automation"))
    };
    Line {
        id: entry.id.clone(),
        symbol,
        state: state.to_owned(),
        tone: Tone::Quiet,
        title: entry.title.clone(),
        project: entry.place.project.clone(),
        detail: String::new(),
        when: Some(When::Due(entry.due)),
        offer: None,
        place: entry.place.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::AutomationPlace;

    fn named(agent: &str) -> String {
        agent.to_uppercase()
    }

    fn written(_: u64) -> Written {
        Written {
            days: 0,
            time: "03:12".into(),
            date: "1.1.".into(),
            day: "1.1.".into(),
        }
    }

    fn place() -> EntryPlace {
        EntryPlace {
            workspace: "w".into(),
            project: "App".into(),
            ..EntryPlace::default()
        }
    }

    fn overview() -> CentralOverview {
        CentralOverview {
            central: "c".into(),
            on: true,
            projects: 1,
            waiting: vec![WaitingEntry {
                id: "tab:1".into(),
                why: WaitsFor::Failure,
                title: "Fix the build".into(),
                detail: String::new(),
                agent: None,
                since: Some(7),
                place: place(),
            }],
            next: vec![NextEntry {
                id: "next:a".into(),
                title: "Nightly".into(),
                due: 9,
                place: place(),
            }],
            ..CentralOverview::default()
        }
    }

    #[test]
    fn the_row_counts_what_waits_and_goes_with_the_workspace() {
        let row = CentralRow::of(&overview()).expect("on");
        assert_eq!(row.waiting, 1);
        assert!(row.spoken.starts_with('1'));
        let off = CentralOverview {
            on: false,
            ..overview()
        };
        assert_eq!(CentralRow::of(&off), None);
    }

    fn lines(overview: &CentralOverview) -> Vec<Line> {
        match Page::of(Some(overview), named) {
            Page::Groups(groups) => groups.into_iter().flat_map(|group| group.lines).collect(),
            other => panic!("no groups but {other:?}"),
        }
    }

    #[test]
    fn a_group_without_entries_does_not_show() {
        let Page::Groups(groups) = Page::of(Some(&overview()), named) else {
            panic!("no groups");
        };
        let kinds: Vec<_> = groups.iter().map(|group| group.kind).collect();
        assert_eq!(kinds, [GroupKind::Waiting, GroupKind::Next]);
        let lines = lines(&overview());
        let of = |line: &Line| (line.tone, line.when, line.offer);
        assert_eq!(
            lines.iter().map(of).collect::<Vec<_>>(),
            [
                (Tone::Fails, Some(When::Ago(7)), Some(Offer::Look)),
                (Tone::Quiet, Some(When::Due(9)), None)
            ]
        );
    }

    #[test]
    fn without_entries_the_page_says_why() {
        let bare = CentralOverview {
            on: true,
            projects: 2,
            ..CentralOverview::default()
        };
        assert_eq!(Page::of(Some(&bare), named), Page::Empty);
        let blind = CentralOverview { projects: 0, ..bare };
        assert_eq!(Page::of(Some(&blind), named), Page::NoProjects);
        assert_eq!(Page::of(None, named), Page::Unreachable);
    }

    #[test]
    fn a_failure_says_so_in_words_and_where_it_comes_from() {
        let mut failing = overview();
        let entry = &mut failing.waiting[0];
        entry.place.automation = Some(AutomationPlace {
            automation: "a".into(),
            name: "Nightly".into(),
            run: Some(7),
        });
        let line = &lines(&failing)[0];
        assert_eq!(line.title, tf("{} fehlgeschlagen", &["Fix the build"]));
        assert_eq!(line.below(100, written), format!("App · {} · 03:12", t("Automation")));
    }

    #[test]
    fn a_running_thread_names_its_agent() {
        let mut running = overview();
        running.running.push(RunningEntry {
            id: "thread:1".into(),
            what: RunningKind::Thread,
            title: "Notes".into(),
            detail: String::new(),
            agent: Some("codex".into()),
            since: None,
            place: place(),
        });
        let line = &lines(&running)[1];
        assert_eq!(
            (line.below(0, written), line.offer),
            ("App · CODEX".into(), Some(Offer::Open))
        );
    }
}
