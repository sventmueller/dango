//! The cards on which the user decides before the central agent's own words leave it (docs/phase-43.md, E626): each
//! counts once and only for what it shows, and stays over a restart.

use std::sync::Arc;

use ide_central::speech;
use ide_central::wire::{Card, CardAsk, CardState, Marks, Said, Task, TaskState};
use ide_core::LockRepairing;
use ide_wire::{Refusal, refusal};
use splat_i18n::{t, tf};

use super::kept::{self, Run, during};
use super::tools::Refused;
use super::{attached, mac, rights_of, services, turn, work};
use crate::automation_book::now;
use crate::hub::Hub;
use crate::tools::for_central::{self, NotGiven, Order};

/// How many cards may wait at once.
const OPEN: usize = 20;
/// The most characters an instruction on a card may have.
pub(super) const TEXT: usize = 50_000;

fn refused(why: &str) -> Refusal {
    Refusal::coded(refusal::FAILED, why)
}

/// Puts `card` before the user, unless the same one waits already.
pub(super) fn put(hub: &Hub, run: &Run, card: Card) -> Result<(), Refused> {
    let has_room = during(hub, run, |kept| {
        let mut waiting = 0;
        for id in kept.history.follows() {
            if let Some(Said::Card(other)) = kept.history.get(id)?.map(|entry| entry.said)
                && other.state == CardState::Open
            {
                if other.ask == card.ask {
                    return Ok(true);
                }
                waiting += 1;
            }
        }
        if waiting >= OPEN {
            return Ok(false);
        }
        kept.history.add(Said::Card(card), now())?;
        Ok(true)
    })?;
    hub.central().stir();
    let full = || format!("{OPEN} cards wait for the user already; have them decide on those first.").into();
    has_room.then_some(()).ok_or_else(full)
}

/// The cards that wait, each with its entry and since when.
pub(super) fn waiting(hub: &Hub) -> Vec<(u64, u64, Card)> {
    let found = kept::where_any(hub, |kept| {
        let mut found = Vec::new();
        for id in kept.history.follows() {
            if let Some(entry) = kept.history.get(id)?
                && let Said::Card(card) = entry.said
                && card.state == CardState::Open
            {
                found.push((id, entry.at, card));
            }
        }
        Ok(found)
    });
    found.unwrap_or_default()
}

/// The open card `id` as the user saw it at `revision`.
fn seen(hub: &Hub, id: u64, revision: u64) -> Result<Card, Refusal> {
    let entry = kept::with(hub, |kept| kept.history.get(id))?;
    let Some(Said::Card(card)) = entry.map(|entry| entry.said) else {
        return Err(Refusal::coded(refusal::GONE, t("Diese Karte gibt es nicht mehr.")));
    };
    if card.state != CardState::Open {
        return Err(refused(t("Über diese Karte ist schon entschieden.")));
    }
    if card.revision != revision {
        return Err(refused(t(
            "Die Karte hat sich inzwischen geändert. Lies sie noch einmal.",
        )));
    }
    Ok(card)
}

fn set(hub: &Hub, id: u64, card: Card) -> Result<(), Refusal> {
    kept::with(hub, |kept| kept.history.change(id, |said| *said = Said::Card(card)))?;
    hub.central().stir();
    Ok(())
}

/// Takes the user's change of the instruction on the card `id`.
pub(super) fn change(
    hub: &Hub,
    (id, revision): (u64, u64),
    new_text: &str,
    (new_project, new_agent): (&str, &str),
) -> Result<(), Refusal> {
    let _alone = deciding(hub);
    let mut card = seen(hub, id, revision)?;
    let new_text = new_text.trim();
    if new_text.is_empty() || new_text.chars().count() > TEXT {
        return Err(refused(&tf(
            "Eine Anweisung hat 1 bis {} Zeichen.",
            &[&TEXT.to_string()],
        )));
    }
    let CardAsk::Work {
        project,
        fits,
        agent,
        agent_name,
        mode,
        thread,
        text,
        ..
    } = &mut card.ask
    else {
        return Err(refused(t("Diese Karte lässt sich nicht ändern.")));
    };
    if thread.is_some() {
        let is_same = project.as_ref().is_some_and(|project| project.workspace == new_project) && agent == new_agent;
        if !is_same {
            return Err(refused(t(
                "Ein begonnener Thread bleibt in seinem Projekt und bei seinem Agenten.",
            )));
        }
    } else {
        let place = work::place(hub, new_project)?;
        let chosen = place.agent(Some(new_agent))?;
        *mode = for_central::mode(hub, &chosen.0, None);
        (*agent, *agent_name) = chosen;
        *project = Some(place.project);
        fits.clear();
    }
    new_text.clone_into(text);
    card.note.clear();
    card.revision += 1;
    set(hub, id, card)
}

/// Held while an instruction goes out, so that neither a card nor the user's words count twice.
pub(super) fn deciding(hub: &Hub) -> std::sync::MutexGuard<'_, ()> {
    (hub.central().talking.deciding).lock_repairing("the cards of the central workspace", |()| {})
}

/// Whether the user's spoken yes counts for `card`.
fn may_go_spoken(hub: &Hub, card: &Card) -> Result<bool, Refusal> {
    kept::with(hub, |kept| {
        let said = kept.history.before_it();
        let spoke = said.iter().filter_map(|entry| match &entry.said {
            Said::User { text, spoken: true, .. } => Some(text.as_str()),
            _ => None,
        });
        Ok(speech::may_go(card, spoke, kept.history.marks()))
    })
}

/// Carries out the user's decision on the card `id` as they saw it at `revision`, or heard it where it is `spoken`.
/// What becomes of it shows on the card.
pub(super) fn answer(hub: &Arc<Hub>, (id, revision): (u64, u64), (go, spoken): (bool, bool)) -> Result<(), Refusal> {
    super::takes(hub, spoken)?;
    let _alone = deciding(hub);
    let mut card = seen(hub, id, revision)?;
    if !go {
        card.state = CardState::Discarded;
        super::services::declined(hub, &card);
        return set(hub, id, card);
    }
    if !hub.central().is_on() {
        return Err(refused(t("Die Zentrale ist ausgeschaltet.")));
    }
    if spoken && !may_go_spoken(hub, &card)? {
        return Err(refused(t("Das geht nur am Bildschirm.")));
    }
    let _admitted = hub.enter();
    match card.ask {
        CardAsk::Work { .. } => give(hub, id, card),
        CardAsk::Search { .. } => search(hub, id, card),
        CardAsk::Calendar { .. } => calendar(hub, id, card),
        CardAsk::Unknown => Err(refused(t("Diese Karte kennt der Server nicht."))),
    }
}

fn give(hub: &Hub, id: u64, mut card: Card) -> Result<(), Refusal> {
    let CardAsk::Work {
        project,
        agent,
        agent_name,
        mode,
        thread,
        title,
        text,
        files,
        ..
    } = card.ask.clone()
    else {
        return Ok(());
    };
    let Some(chosen) = project else {
        return Err(refused(t("Wähle zuerst das Projekt.")));
    };
    let place = work::place(hub, &chosen.workspace)?;
    let tab = thread.as_ref().map(|thread| work::tab_of(hub, thread)).transpose();
    let tab = tab?;
    if tab.is_none() {
        place.agent(Some(&agent))?;
    }
    let now_mode = for_central::mode(hub, &agent, tab.as_deref());
    if mode != now_mode {
        if let CardAsk::Work { mode, .. } = &mut card.ask {
            *mode = now_mode;
        }
        card.revision += 1;
        t("Der Modus hat sich seitdem geändert.").clone_into(&mut card.note);
        set(hub, id, card)?;
        return Err(refused(t(
            "Die Karte hat sich inzwischen geändert. Lies sie noch einmal.",
        )));
    }
    let order = Order {
        text: &text,
        files: attached::handed(hub, &files)?,
        marks: rights_of(card.marks),
        counts: &|| true,
    };
    let taken = Card {
        state: CardState::Taken,
        ..card.clone()
    };
    // It stands as taken on the disk before it leaves, so an end of the server in between shows.
    set(hub, id, taken)?;
    let given = match &tab {
        Some(tab) => for_central::go_on(hub, tab, &order),
        None => for_central::start(hub, &agent, &place.folder, &order),
    };
    let mut entry = None;
    let (state, note) = match given {
        Ok(given) => {
            entry = Some(Said::Task(Task {
                project: chosen,
                thread: given.thread,
                tab: given.tab,
                agent: agent_name,
                title,
                state: TaskState::Running,
                line: String::new(),
                text: text.clone(),
                from: None,
            }));
            (CardState::Done, String::new())
        }
        Err(NotGiven::Full) => (
            CardState::Open,
            t("Drei Threads der Zentrale arbeiten schon. Warte, bis einer fertig ist, oder halte einen an.").to_owned(),
        ),
        Err(NotGiven::Not(why)) => (CardState::Failed, why),
        Err(NotGiven::Unclear(why)) => (CardState::Unclear, why),
    };
    (card.state, card.note) = (state, note);
    set(hub, id, card)?;
    if let Some(entry) = entry {
        kept::with(hub, |kept| kept.history.add(entry, now()))?;
    }
    Ok(())
}

fn search(hub: &Arc<Hub>, id: u64, mut card: Card) -> Result<(), Refusal> {
    let taken = Card {
        state: CardState::Taken,
        ..card.clone()
    };
    set(hub, id, taken)?;
    let found = services::agreed(hub, id, &card);
    let entry: Option<(Said, Marks)> = match found {
        Ok(found) => {
            card.state = CardState::Done;
            Some(found)
        }
        Err(why) => {
            card.state = CardState::Failed;
            card.note = why.why;
            None
        }
    };
    set(hub, id, card)?;
    if let Some((found, marks)) = entry {
        kept::with(hub, |kept| {
            kept.history.mark(marks)?;
            kept.history.add(found, now())
        })?;
        turn::rouse(hub);
    }
    Ok(())
}

/// Changes the event or the reminder just as the card shows it.
fn calendar(hub: &Hub, id: u64, mut card: Card) -> Result<(), Refusal> {
    let CardAsk::Calendar { change, .. } = &card.ask else {
        return Ok(());
    };
    let change = change.clone();
    let taken = Card {
        state: CardState::Taken,
        ..card.clone()
    };
    set(hub, id, taken)?;
    (card.state, card.note) = match mac::agreed(hub, &change) {
        Ok(()) => (CardState::Done, String::new()),
        Err((true, why)) => (CardState::Unclear, why),
        Err((false, why)) => (CardState::Failed, why),
    };
    set(hub, id, card)
}
