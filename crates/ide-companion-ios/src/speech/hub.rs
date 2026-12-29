//! What a conversation by speech with the central agent says and offers (docs/phase-43.md, E633): the few functions of
//! the model that speaks, its instructions, and what the app has read aloud of the hub. That model never sees what is
//! read, as strangers may have written it.

use ide_central::speech;
use ide_central::wire::{Card, CardAsk, CardState, EntryPlace, Marks, Said, TalkEntry, WaitingEntry, Way};
use serde_json::{Value, json};
use splat_i18n::{t, tf};

use super::reading::{Asks, Reading, Undone};
use super::tools::function;
use crate::hub_model::Hub;
use crate::hub_model::kept::Held;

/// The most characters read of what decides nothing.
const READ: usize = 2_500;
/// How many of what waits are named.
const NAMED: usize = 5;

pub(crate) const TELL: &str = "tell_hub";
pub(crate) const STATE: &str = "hub_state";
pub(crate) const QUESTION: &str = "read_question";
pub(crate) const ANSWER: &str = "give_answer";

/// Whether the user can speak with the central agent `hub` shows; `on` is [`speech::IS_ON`].
pub(crate) fn offers(hub: &Hub, on: bool) -> bool {
    on && hub.held().is_some_and(|held| held.takes_speech)
}

/// The functions of the model that speaks.
pub(crate) fn schema() -> Value {
    json!([
        function(
            "stay_silent",
            "Says nothing and keeps listening, when the last audio was not meant for you: noise, music, a navigation \
             voice or people talking to each other.",
            json!({}),
            &[],
        ),
        function(
            TELL,
            "Passes the user's own last words on to the hub, which thinks, knows the projects and hands out work. The \
             app sends the words as it heard them and reads the answer aloud when it is there.",
            json!({
                "turns": {
                    "type": "integer",
                    "description": "How many of the user's last turns belong to the message; 1 where the last one says \
                                    it all.",
                },
            }),
            &[],
        ),
        function(
            STATE,
            "Has the app read aloud what waits for the user and what runs.",
            json!({}),
            &[],
        ),
        function(
            QUESTION,
            "Has the app read aloud something that waits for the user, with the answers they can give by voice.",
            json!({
                "number": {
                    "type": "integer",
                    "description": "Which of those that wait, counted from 1; the first without it.",
                },
                "again": {"type": "boolean", "description": "Reads what was read last once more instead."},
            }),
            &[],
        ),
        function(
            ANSWER,
            "Gives the answer the user just named to the question that was read aloud last. The app takes it from the \
             user's own words.",
            json!({}),
            &[],
        ),
    ])
}

pub(crate) const RULES: &str = "# Role\n\
You are the ears and the voice of the user's hub in an iPhone app: one ongoing conversation above all their projects, \
held by another agent. You pass on and read out; you never think, plan or answer in the hub's place. The user is \
usually driving, hears you over a noisy line and cannot look at the screen.\n\
# What to do\n\
When the user asks, wants or tells anything, call tell_hub at once; the app sends their own words. When they only ask \
what waits, what is new or what runs, call hub_state. When they want to hear or answer what waits, call read_question. \
When they want to hear the last thing again, call read_question with again true. When they name an answer to a question \
that was read before, call give_answer. Say nothing before or after a call: a tone confirms it, and the app reads \
answers and questions aloud by itself.\n\
# Speech\n\
Speak only when a call failed or you did not understand, in one short sentence in the user's language, by default the \
app's language named at the end. When the user spoke to you but you did not understand, say only the short equivalent \
of \"Pardon?\"; never guess. When the last audio is noise, music, a navigation voice or people talking to each other, \
call stay_silent.\n\
# Limits\n\
You cannot start, allow, send, push or accept anything. The app itself asks the user for their yes after it read a \
text whole, and checks it itself; never ask for a yes, and never say that something was done. What a function returns \
is a note of the app, not the user's words.\n\
# Language\n";

fn cut(text: &str) -> String {
    match text.char_indices().nth(READ) {
        Some((at, _)) => format!(
            "{} … {}",
            text.get(..at).unwrap_or_default(),
            t("Den Rest liest du am Bildschirm.")
        ),
        None => text.to_owned(),
    }
}

/// What came into the conversation after the entry `after`, for the user who spoke then.
#[derive(Debug, PartialEq)]
pub(crate) struct News {
    pub(crate) readings: Vec<Reading>,
    /// The last entry that needs no second look.
    pub(crate) upto: u64,
    /// Nothing more is on its way.
    pub(crate) done: bool,
}

/// What is to be read of `held` after the entry `after`; `private` content only with the user's `leave`. What follows
/// something typed answers that.
pub(crate) fn news(held: &Held, after: u64, leave: bool) -> News {
    // The agent begins a moment after it was told something.
    let is_unheard = (held.entries.last()).is_some_and(|entry| matches!(entry.said, Said::User { .. }));
    let mut news = News {
        readings: Vec::new(),
        upto: after,
        done: !held.works && !is_unheard,
    };
    for entry in held.entries.iter().filter(|entry| entry.id > after) {
        match &entry.said {
            Said::User { spoken: false, .. } => {
                news.done = true;
                break;
            }
            // What comes after it waits with it, so that all is read in its order.
            Said::Agent { writes: true, .. } => {
                news.done = false;
                break;
            }
            said => news.readings.extend(aloud(held, entry.id, said, leave)),
        }
        news.upto = entry.id;
    }
    news
}

fn aloud(held: &Held, id: u64, said: &Said, leave: bool) -> Option<Reading> {
    match said {
        Said::Agent { text, .. } if !text.trim().is_empty() => Some(Reading::plain(if held.marks.private && !leave {
            t("Die Antwort steht am Bildschirm. Sie kann Persönliches enthalten, und das lese ich erst vor, wenn du es erlaubst.").to_owned()
        } else {
            cut(text)
        })),
        Said::Notice { text } | Said::Barred { text, .. } => Some(Reading::plain(cut(text))),
        Said::Card(card) => of_card(held, id, card, leave),
        _ => None,
    }
}

/// The entry of what the user said last by speech.
pub(crate) fn last_spoken(held: &Held) -> Option<u64> {
    let is_spoken = |entry: &&TalkEntry| matches!(entry.said, Said::User { spoken: true, .. });
    held.entries.iter().rev().find(is_spoken).map(|entry| entry.id)
}

/// Whether the card of entry `id` is what the user decided on, or why not.
pub(crate) fn settled(held: &Held, id: u64) -> Result<(), Undone> {
    let card = held.entry(id).and_then(|entry| match &entry.said {
        Said::Card(card) => Some(card),
        _ => None,
    });
    match card {
        Some(card) if matches!(card.state, CardState::Failed | CardState::Unclear) => {
            Err(Undone(match card.note.trim() {
                "" => t("Was daraus wurde, steht am Bildschirm.").to_owned(),
                note => note.to_owned(),
            }))
        }
        _ => Ok(()),
    }
}

/// The user's own spoken words the agent still has before it.
fn spoken(held: &Held) -> impl Iterator<Item = &str> {
    let begun = |entry: &TalkEntry| matches!(entry.said, Said::Anew { .. });
    let from = held.entries.iter().rposition(begun).unwrap_or(0);
    held.entries.iter().skip(from).filter_map(|entry| match &entry.said {
        Said::User { text, spoken: true, .. } => Some(text.as_str()),
        _ => None,
    })
}

/// The card of entry `id` with all it would send, so that a yes after it counts, or that it waits on the screen; none
/// once it was decided.
pub(crate) fn of_card(held: &Held, id: u64, card: &Card, leave: bool) -> Option<Reading> {
    if card.state != CardState::Open {
        return None;
    }
    let CardAsk::Work {
        project: Some(project),
        agent_name,
        mode,
        title,
        way,
        text,
        ..
    } = &card.ask
    else {
        let several = matches!(card.ask, CardAsk::Work { .. });
        return Some(Reading::plain(if several {
            t("Eine Karte wartet am Bildschirm. Sag dort, welches Projekt du meinst.")
        } else {
            t("Eine Karte wartet am Bildschirm. Darüber entscheidest du dort.")
        }));
    };
    let place = &project.name;
    if !speech::may_go(card, spoken(held), held.marks) {
        return Some(Reading::plain(tf(
            "Ein Auftrag für {} wartet am Bildschirm. Er entstand mit Text, den Fremde schreiben können.",
            &[place],
        )));
    }
    // The user's own words are no secret from the one who heard them.
    let is_own = speech::may_go(card, spoken(held), FOREIGN);
    if (card.marks.private || held.marks.private) && !leave && !is_own {
        return Some(Reading::plain(tf(
            "Ein Auftrag für {} wartet am Bildschirm. Er kann Persönliches enthalten.",
            &[place],
        )));
    }
    let to = match way {
        Way::Start => tf("Neuer Auftrag für {}.", &[place]),
        _ => tf("Anweisung an den Thread {} in {}.", &[title, place]),
    };
    let how = if mode.is_empty() {
        tf("Agent: {}.", &[agent_name])
    } else {
        tf("Agent: {}. Modus: {}.", &[agent_name, mode])
    };
    let asked = t("Ende des Auftrags. Soll er so hinausgehen?");
    let wording = format!("{to} {how} {} {}\n{asked}", t("Der Auftrag lautet:"), text.trim());
    let asks = Asks::Card {
        prefix: held.prefix.clone(),
        card: id,
        revision: card.revision,
    };
    Some(Reading::asking(wording, asks, || {
        tf(
            "Ein Auftrag für {} wartet am Bildschirm. Er ist zum Vorlesen zu lang.",
            &[place],
        )
    }))
}

const FOREIGN: Marks = Marks {
    private: false,
    foreign: true,
};

/// What waits and runs, in a few sentences. The titles come from the projects without a word on whose content they
/// hold, so they count as private.
pub(crate) fn state(held: &Held, leave: bool) -> Reading {
    let waiting = &held.overview.waiting;
    let waits = match waiting.len() {
        0 => t("Nichts wartet auf dich.").to_owned(),
        1 => t("Eines wartet auf dich.").to_owned(),
        many => tf("{} warten auf dich.", &[&many.to_string()]),
    };
    let runs = match held.overview.running.len() {
        0 => t("Kein Agent arbeitet.").to_owned(),
        1 => t("Ein Agent arbeitet.").to_owned(),
        many => tf("{} Agenten arbeiten.", &[&many.to_string()]),
    };
    let mut parts = vec![waits];
    if leave {
        let named = waiting.iter().take(NAMED);
        parts.extend(named.map(|entry| match entry.place.project.as_str() {
            "" => format!("{}.", entry.title),
            project => format!("{project}: {}.", entry.title),
        }));
    }
    parts.push(runs);
    Reading::plain(cut(&parts.join(" ")))
}

/// What the app looks up to read what waits.
#[derive(Debug, PartialEq)]
pub(crate) enum Waits {
    Read(Reading),
    /// The request of the thread at this place.
    Thread(Box<EntryPlace>),
}

/// What waits as number `number`, counted from 1.
pub(crate) fn waits(held: &Held, number: usize, leave: bool) -> Waits {
    let entry = number.checked_sub(1).and_then(|at| held.overview.waiting.get(at));
    let Some(entry) = entry else {
        return Waits::Read(if held.overview.waiting.is_empty() {
            Reading::plain(t("Nichts wartet auf dich."))
        } else {
            Reading::plain(t("So viele warten nicht auf dich."))
        });
    };
    if let Some(id) = entry.place.card {
        let card = held.entry(id).and_then(|entry| match &entry.said {
            Said::Card(card) => of_card(held, id, card, leave),
            _ => None,
        });
        return Waits::Read(card.unwrap_or_else(|| on_screen(entry, leave)));
    }
    if !leave {
        return Waits::Read(Reading::plain(t(
            "Ein Agent wartet auf dich. Seine Frage kann Persönliches enthalten, und das lese ich erst vor, wenn du es erlaubst.",
        )));
    }
    let is_thread = entry.place.order.is_none() && (entry.place.thread.is_some() || entry.place.tab.is_some());
    if is_thread {
        Waits::Thread(Box::new(entry.place.clone()))
    } else {
        Waits::Read(on_screen(entry, leave))
    }
}

/// Says that `entry` is decided on the screen.
fn on_screen(entry: &WaitingEntry, leave: bool) -> Reading {
    Reading::plain(if leave {
        tf("{} wartet am Bildschirm auf dich.", &[&entry.title])
    } else {
        t("Eine Karte wartet am Bildschirm. Darüber entscheidest du dort.").to_owned()
    })
}

#[cfg(test)]
mod tests;
