//! What the hub's screen lists: how old it is where the Mac says nothing, what waits for the user, and the conversation
//! with what they wrote and has not arrived yet.

use std::time::Duration;

use ide_central::model::{GroupKind, Page, Tone, When, Written};
use ide_central::wire::{EntryPlace, Said, TalkEntry, Task, TaskState};
use ide_companion::outbox::{Entry, Note};
use splat_i18n::{t, tf};

use super::Hub;
use super::cards::CardView;

/// How many of the latest entries show at first, and how many more each time the user asks for earlier ones.
pub(crate) const PAGE: usize = 20;

/// How a line looks beside its words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Look {
    Asks,
    Failed,
    Quiet,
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
    Waiting {
        symbol: &'static str,
        look: Look,
        title: String,
        below: String,
        place: EntryPlace,
    },
    NothingWaits,
    /// Leads to what was said before.
    Earlier,
    /// What the user or an agent said, or a service brought.
    Text {
        id: u64,
        who: String,
        own: bool,
        text: String,
    },
    /// Something that happened, in a line.
    Small {
        id: u64,
        symbol: &'static str,
        look: Look,
        text: String,
    },
    Card(CardView),
    /// Work an agent in a project does.
    Task {
        id: u64,
        symbol: &'static str,
        look: Look,
        title: String,
        below: String,
        line: String,
        place: EntryPlace,
    },
    Going {
        id: String,
        text: String,
        going: Going,
    },
    Works,
    /// Nobody said anything yet.
    Silence,
}

impl Row {
    /// The entry of the conversation it shows.
    pub(crate) fn entry(&self) -> Option<u64> {
        match self {
            Row::Text { id, .. } | Row::Small { id, .. } | Row::Task { id, .. } => Some(*id),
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
    let mut waiting = waiting(&held.overview, seen);
    if waiting.is_empty() {
        waiting.push(Row::NothingWaits);
    }
    sections.push(Section {
        title: Some(GroupKind::Waiting.title()),
        rows: waiting,
    });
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

fn waiting(overview: &ide_central::wire::CentralOverview, seen: &Seen<'_>) -> Vec<Row> {
    let Page::Groups(groups) = Page::of(Some(overview), seen.named) else {
        return Vec::new();
    };
    (groups.into_iter())
        .filter(|group| group.kind == GroupKind::Waiting)
        .flat_map(|group| group.lines)
        .map(|line| {
            let mut below = line.below(seen.now, seen.written);
            if !line.detail.is_empty() {
                below = format!("{}\n{below}", line.detail);
            }
            Row::Waiting {
                symbol: line.symbol,
                look: if line.tone == Tone::Fails {
                    Look::Failed
                } else {
                    Look::Asks
                },
                title: line.title,
                below,
                place: line.place,
            }
        })
        .collect()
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
    rows.extend(held.entries[from..].iter().map(|entry| row(&held.prefix, entry)));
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
    rows
}

/// Whether `known` is what the user wrote with `entry`, which a look may bring before the answer to it.
fn is_same(known: &TalkEntry, entry: &Entry) -> bool {
    let after = Duration::from_secs(known.at + 1).as_secs_f64() * 1000.0 >= entry.command.sent;
    after && matches!(&known.said, Said::User { text, .. } if text.trim() == entry.text().trim())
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
        Said::User { text, project, spoken } => Row::Text {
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
        Said::Noted { text, proposed, .. } if *proposed => small(
            "note.text.badge.plus",
            tf("Vorschlag für eine Notiz, den du am Mac übernehmen kannst: {}", &[text]),
        ),
        Said::Noted { text, .. } => small("note.text", tf("Gemerkt: {}", &[text])),
        Said::Anew { summary } if summary.is_empty() => small("sunrise", t("Neuer Tag").to_owned()),
        Said::Anew { summary } => small("sunrise", summary.clone()),
        Said::Drafted { title, .. } => small("square.and.pencil", tf("Entwurf am Mac: {}", &[title])),
        Said::Barred { text, .. } => small("lock", text.clone()),
        Said::Notice { text } => small("info.circle", text.clone()),
        Said::Unknown => small(
            "macbook",
            t("Das zeigt erst eine neuere App. Sieh es am Mac an.").to_owned(),
        ),
    }
}

fn of_task(id: u64, task: &Task) -> Row {
    let (symbol, look, state) = match task.state {
        TaskState::Running => ("play.circle", Look::Quiet, t("Läuft")),
        TaskState::Waits => ("hand.raised", Look::Asks, t("Wartet auf dich")),
        TaskState::Failed => ("exclamationmark.triangle", Look::Failed, t("Fehlgeschlagen")),
        TaskState::Done => ("checkmark.circle", Look::Quiet, t("Erledigt")),
        TaskState::Closed => ("xmark.circle", Look::Quiet, t("Geschlossen")),
        TaskState::Unknown => ("questionmark.circle", Look::Quiet, t("Unbekannter Stand")),
    };
    let title = if task.title.is_empty() { &task.text } else { &task.title };
    Row::Task {
        id,
        symbol,
        look,
        title: title.clone(),
        below: format!("{} · {} · {state}", task.project.name, task.agent),
        line: task.line.clone(),
        place: EntryPlace {
            workspace: task.project.workspace.clone(),
            project: task.project.name.clone(),
            tab: Some(task.tab.clone()),
            thread: Some(task.thread.clone()),
            ..EntryPlace::default()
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
