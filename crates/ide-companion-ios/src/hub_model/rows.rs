//! What the hub's screen lists: how old it is where the Mac says nothing, what waits for the user, and the conversation
//! with what they wrote and has not arrived yet.

use std::time::Duration;

use ide_central::model::card::TaskFace;
use ide_central::model::talk::marked;
use ide_central::model::{GroupKind, Line, Page, Tone, When, Written};
use ide_central::wire::{
    CentralOverview, DraftAttachment, EntryPlace, Said, SettingsPage, TalkEntry, Task, TaskState, WaitsFor,
};
use ide_companion::outbox::{Entry, Note};
use splat_i18n::{t, tf};

use super::Hub;
use super::cards::CardView;
use super::pages::Area;

/// How many of the latest entries show at first, and how many more each time the user asks for earlier ones.
pub(crate) const PAGE: usize = 20;
/// How many of what runs and of what comes next stand above the conversation; their pages list all.
const RUNNING: usize = 5;
const NEXT: usize = 3;

/// How a line looks beside its words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Look {
    Asks,
    Failed,
    Works,
    Quiet,
}

/// Where a tap on a row leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum To {
    /// To what the entry names in a project or in the conversation.
    Place(Box<EntryPlace>),
    /// To a page of the central workspace, or what of it has this id.
    Area(Area, Option<String>),
    /// Nowhere on the iPhone, for this reason.
    Told(String),
}

/// How far something the user wrote came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Going {
    /// It goes out once the Mac answers.
    Waits,
    Sending,
    Refused(String),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Row {
    /// Nothing here is confirmed by the Mac.
    Stale(String),
    /// Something that opens: an entry of the overview, or one of the conversation by its id.
    Lead {
        id: Option<u64>,
        symbol: &'static str,
        look: Look,
        title: String,
        below: String,
        to: To,
    },
    NothingWaits,
    NothingRuns,
    /// Leads to the page with all of a kind.
    All(Area),
    /// Leads to what was said before.
    Earlier,
    /// What the user or an agent said, or a service brought.
    Text {
        id: u64,
        who: String,
        own: bool,
        text: String,
    },
    /// A file the user attached to what they said.
    File {
        id: u64,
        file: String,
        name: String,
        size: u64,
    },
    /// Something that happened, in a line.
    Small {
        id: u64,
        symbol: &'static str,
        look: Look,
        text: String,
    },
    Card(CardView),
    Going {
        id: String,
        text: String,
        going: Going,
    },
    Works,
    /// Whose content the agent has before it.
    Marked(&'static str),
    /// Nobody said anything yet.
    Silence,
}

impl Row {
    /// The entry of the conversation it shows.
    pub(crate) fn entry(&self) -> Option<u64> {
        match self {
            Row::Text { id, .. } | Row::Small { id, .. } => Some(*id),
            Row::Lead { id, .. } => *id,
            Row::Card(card) => Some(card.id),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Section {
    pub(crate) title: Option<&'static str>,
    pub(crate) rows: Vec<Row>,
}

/// What the screen knows besides the hub.
pub(crate) struct Seen<'a> {
    /// What the user wrote that still waits in the outbox, and whether the command of an id is on its way now.
    pub(crate) outbox: &'a [Entry],
    pub(crate) sending: &'a dyn Fn(&str) -> bool,
    /// How many entries show at most.
    pub(crate) most: usize,
    /// In seconds since 1970.
    pub(crate) now: u64,
    pub(crate) written: &'a dyn Fn(u64) -> Written,
    /// Names an agent by its id.
    pub(crate) named: &'a dyn Fn(&str) -> String,
}

/// The sections of the screen; none while there is no hub.
pub(crate) fn sections(hub: &Hub, seen: &Seen<'_>) -> Vec<Section> {
    let Some(held) = hub.held() else {
        return Vec::new();
    };
    let mut sections = Vec::new();
    if !hub.is_current() {
        sections.push(Section {
            title: None,
            rows: vec![Row::Stale(stale(hub.silent(), held.read, seen))],
        });
    }
    sections.extend(overview(&held.overview, seen));
    sections.push(Section {
        title: Some(t("Gespräch")),
        rows: talk(hub, seen),
    });
    sections
}

/// How old what shows is, why, and what becomes of what the user does meanwhile.
fn stale(silent: Option<&str>, read: f64, seen: &Seen<'_>) -> String {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a time since 1970 in whole seconds"
    )]
    let at = When::At((read / 1000.0) as u64).words(seen.now, seen.written);
    let stand = tf("Stand: {}", &[&at]);
    match silent {
        None => format!("{stand}\n{}", t("Wird aktualisiert …")),
        Some(why) => {
            let then =
                t("Was du schreibst, geht hinaus, sobald der Mac antwortet. Karten kannst du erst dann entscheiden.");
            format!("{stand}\n{why}\n{then}")
        }
    }
}

/// What waits, runs and comes next. What waits always has its section, as an answer to what the user opens the app for.
fn overview(overview: &CentralOverview, seen: &Seen<'_>) -> Vec<Section> {
    let page = Page::of(Some(overview), seen.named);
    let nobody = page == Page::NoProjects;
    let mut groups = match page {
        Page::Groups(groups) => groups,
        _ => Vec::new(),
    };
    let mut rows_of = |kind: GroupKind, most: usize| {
        let group = groups.iter().position(|group| group.kind == kind);
        let lines = group.map_or_else(Vec::new, |at| groups.swap_remove(at).lines);
        let more = lines.len() > most;
        let rows = lines.into_iter().take(most).map(|line| lead(line, overview, seen));
        (rows.collect::<Vec<Row>>(), more)
    };
    let (mut waiting, _) = rows_of(GroupKind::Waiting, usize::MAX);
    if waiting.is_empty() {
        waiting.push(Row::NothingWaits);
    }
    if nobody {
        waiting.push(Row::Lead {
            id: None,
            symbol: "eye.slash",
            look: Look::Quiet,
            title: t("Kein Projekt ausgewählt").to_owned(),
            below: t("Wähle die Projekte, die die Zentrale sehen darf.").to_owned(),
            to: To::Area(Area::Settings, None),
        });
    }
    let mut sections = vec![Section {
        title: Some(GroupKind::Waiting.title()),
        rows: waiting,
    }];
    for (kind, most, area) in [
        (GroupKind::Running, RUNNING, Area::Tasks),
        (GroupKind::Next, NEXT, Area::Plans),
    ] {
        let (mut rows, more) = rows_of(kind, most);
        // Threads that rest are open as well, and automations failed, so the ways to all stand with nothing before them.
        let leads = more || !nobody;
        if rows.is_empty() && leads && kind == GroupKind::Running {
            rows.push(Row::NothingRuns);
        }
        rows.extend(leads.then_some(Row::All(area)));
        if rows.is_empty() {
            continue;
        }
        sections.push(Section {
            title: Some(kind.title()),
            rows,
        });
    }
    sections
}

fn lead(line: Line, overview: &CentralOverview, seen: &Seen<'_>) -> Row {
    let mut below = line.below(seen.now, seen.written);
    if !line.detail.is_empty() {
        below = format!("{}\n{below}", line.detail);
    }
    let signs_in = |entry: &&ide_central::wire::WaitingEntry| entry.id == line.id && entry.why == WaitsFor::SignIn;
    let to = if overview.waiting.iter().any(|entry| signs_in(&entry)) {
        let why = t("Melde dich am Mac in den Einstellungen unter „Konnektoren“ neu an.");
        below = format!("{below}\n{why}");
        To::Told(why.to_owned())
    } else {
        to(line.place, &overview.central)
    };
    Row::Lead {
        id: None,
        symbol: line.symbol,
        look: look(line.tone),
        title: line.title,
        below,
        to,
    }
}

pub(crate) fn look(tone: Tone) -> Look {
    match tone {
        Tone::Asks | Tone::Tells => Look::Asks,
        Tone::Fails => Look::Failed,
        Tone::Works => Look::Works,
        Tone::Quiet => Look::Quiet,
    }
}

/// Where `place` leads, which may be a page of the workspace `central` itself.
pub(crate) fn to(place: EntryPlace, central: &str) -> To {
    if let Some(draft) = place.draft {
        return To::Area(Area::Drafts, Some(draft));
    }
    match &place.automation {
        Some(automation) if place.workspace == central => To::Area(Area::Plans, Some(automation.automation.clone())),
        _ => To::Place(Box::new(place)),
    }
}

fn talk(hub: &Hub, seen: &Seen<'_>) -> Vec<Row> {
    let Some(held) = hub.held() else {
        return Vec::new();
    };
    let from = held.entries.len().saturating_sub(seen.most);
    let mut rows = Vec::new();
    if from > 0 || held.earlier {
        rows.push(Row::Earlier);
    }
    for entry in &held.entries[from..] {
        rows.push(row(&held.prefix, entry));
        rows.extend(files(entry));
    }
    let writes = |entry: &TalkEntry| matches!(entry.said, Said::Agent { writes: true, .. });
    if held.works && !held.entries.last().is_some_and(writes) {
        rows.push(Row::Works);
    }
    let arrived = |entry: &&Entry| !held.entries.iter().any(|known| is_same(known, entry));
    rows.extend(
        seen.outbox
            .iter()
            .filter(arrived)
            .map(|entry| going(entry, seen.sending)),
    );
    if rows.is_empty() {
        rows.push(Row::Silence);
    }
    rows.extend(marked(held.marks).map(Row::Marked));
    rows
}

/// Whether `known` is what the user wrote with `entry`, which a look may bring before the answer to it.
fn is_same(known: &TalkEntry, entry: &Entry) -> bool {
    let after = Duration::from_secs(known.at + 1).as_secs_f64() * 1000.0 >= entry.command.sent;
    after
        && matches!(&known.said, Said::User { text, files, .. } if files.is_empty() && text.trim() == entry.text().trim())
}

fn going(entry: &Entry, sending: &dyn Fn(&str) -> bool) -> Row {
    let id = entry.command.id.clone();
    let going = match &entry.note {
        Some(Note::Refused(why) | Note::Closed(why)) => Going::Refused(why.clone()),
        _ if sending(&id) => Going::Sending,
        _ => Going::Waits,
    };
    Row::Going {
        id,
        text: entry.text().to_owned(),
        going,
    }
}

fn files(entry: &TalkEntry) -> Vec<Row> {
    let Said::User { files, .. } = &entry.said else {
        return Vec::new();
    };
    let row = |file: &DraftAttachment| Row::File {
        id: entry.id,
        file: file.id.clone(),
        name: file.name.clone(),
        size: file.size,
    };
    files.iter().map(row).collect()
}

/// How `entry` of the server with the ids `server` reads.
fn row(server: &str, entry: &TalkEntry) -> Row {
    let id = entry.id;
    let small = |symbol, text: String| Row::Small {
        id,
        symbol,
        look: Look::Quiet,
        text,
    };
    match &entry.said {
        Said::User {
            text, project, spoken, ..
        } => Row::Text {
            id,
            who: match (project, spoken) {
                (Some(project), true) => tf("Du, gesprochen für {}", &[&project.name]),
                (Some(project), false) => tf("Du, für {}", &[&project.name]),
                (None, true) => t("Du, gesprochen").to_owned(),
                (None, false) => t("Du").to_owned(),
            },
            own: true,
            text: text.clone(),
        },
        Said::Agent { text, agent, .. } => Row::Text {
            id,
            who: agent.clone(),
            own: false,
            text: text.clone(),
        },
        Said::Found { connection, text, .. } => Row::Text {
            id,
            who: tf("Antwort von {}", &[connection]),
            own: false,
            text: text.clone(),
        },
        Said::Step { text, failed } => Row::Small {
            id,
            symbol: if *failed { "xmark.circle" } else { "checkmark.circle" },
            look: if *failed { Look::Failed } else { Look::Quiet },
            text: text.clone(),
        },
        Said::Card(card) => Row::Card(CardView::of(server, id, card)),
        Said::Task(task) => of_task(id, task),
        Said::Noted { text, proposed, .. } if *proposed => Row::Lead {
            id: Some(id),
            symbol: "note.text.badge.plus",
            look: Look::Asks,
            title: t("Vorschlag für eine Notiz").to_owned(),
            below: text.clone(),
            to: To::Area(Area::Memory, None),
        },
        Said::Noted { text, .. } => small("note.text", tf("Gemerkt: {}", &[text])),
        Said::Anew { summary } if summary.is_empty() => small("sunrise", t("Neuer Tag").to_owned()),
        Said::Anew { summary } => small("sunrise", summary.clone()),
        Said::Drafted { draft, title } => Row::Lead {
            id: Some(id),
            symbol: "square.and.pencil",
            look: Look::Quiet,
            title: title.clone(),
            below: t("Entwurf").to_owned(),
            to: To::Area(Area::Drafts, Some(draft.clone())),
        },
        Said::Barred { text, page } => barred(id, text, *page),
        Said::Notice { text } => small("info.circle", text.clone()),
        Said::Unknown => small(
            "macbook",
            t("Das zeigt erst eine neuere App. Sieh es am Mac an.").to_owned(),
        ),
    }
}

/// What it could not look at, and where that can be changed.
fn barred(id: u64, text: &str, page: SettingsPage) -> Row {
    let (below, to) = match page {
        SettingsPage::Central => (t("Zentrale einstellen …"), To::Area(Area::Settings, None)),
        SettingsPage::Connectors => {
            let why = t("Dienste verbindest du am Mac in den Einstellungen unter „Konnektoren“.");
            (why, To::Told(why.to_owned()))
        }
        SettingsPage::MacSources => {
            let why = t("Das erlaubst du am Mac in den Einstellungen unter „Mac-Quellen“.");
            (why, To::Told(why.to_owned()))
        }
        SettingsPage::Unknown => {
            return Row::Small {
                id,
                symbol: "lock",
                look: Look::Quiet,
                text: text.to_owned(),
            };
        }
    };
    Row::Lead {
        id: Some(id),
        symbol: "lock",
        look: Look::Quiet,
        title: text.to_owned(),
        below: below.to_owned(),
        to,
    }
}

fn of_task(id: u64, task: &Task) -> Row {
    let face = TaskFace::of(task);
    let below = [face.below, face.line].into_iter().filter(|line| !line.is_empty());
    Row::Lead {
        id: Some(id),
        symbol: match task.state {
            TaskState::Waits => "hand.raised",
            TaskState::Done => "checkmark.circle",
            TaskState::Closed => "xmark.circle",
            _ => face.symbol,
        },
        look: match task.state {
            TaskState::Running => Look::Works,
            TaskState::Waits => Look::Asks,
            TaskState::Failed => Look::Failed,
            _ => Look::Quiet,
        },
        title: face.title,
        below: below.collect::<Vec<_>>().join("\n"),
        to: if face.opens {
            To::Place(Box::new(EntryPlace {
                workspace: task.project.workspace.clone(),
                project: task.project.name.clone(),
                tab: Some(task.tab.clone()),
                thread: Some(task.thread.clone()),
                ..EntryPlace::default()
            }))
        } else {
            To::Told(t("Dieser Thread ist geschlossen. Seinen Verlauf zeigt der Mac.").to_owned())
        },
    }
}

/// Where the row of entry `id` stands in `sections`.
pub(crate) fn find(sections: &[Section], id: u64) -> Option<(usize, usize)> {
    (sections.iter().enumerate()).find_map(|(section, of)| {
        let row = of.rows.iter().position(|row| row.entry() == Some(id))?;
        Some((section, row))
    })
}

/// How a list goes from one state to the next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Change {
    None,
    /// In rows alone, each by its section and place: those that show something else now, and those new at the end of
    /// their section.
    Rows {
        changed: Vec<(usize, usize)>,
        new: Vec<(usize, usize)>,
    },
    Whole,
}

pub(crate) fn change(old: &[Section], new: &[Section]) -> Change {
    if old == new {
        return Change::None;
    }
    let grew = |(old, new): (&Section, &Section)| old.title == new.title && old.rows.len() <= new.rows.len();
    if old.len() != new.len() || !old.iter().zip(new).all(grew) {
        return Change::Whole;
    }
    let (mut changed, mut added) = (Vec::new(), Vec::new());
    for (section, (old, new)) in old.iter().zip(new).enumerate() {
        let differs = |row: &usize| old.rows[*row] != new.rows[*row];
        changed.extend((0..old.rows.len()).filter(differs).map(|row| (section, row)));
        added.extend((old.rows.len()..new.rows.len()).map(|row| (section, row)));
    }
    Change::Rows { changed, new: added }
}
