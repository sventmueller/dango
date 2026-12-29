//! What the central agent has of the user's Mac (docs/phase-44.md, E640–E642): it reads the calendar, the reminders and
//! the released chats, prepares a change of the first two for a card, and writes replies the user sends in their app.

use ide_central::wire::{Card, CardAsk, CardState, Marks, Said, SettingsPage};
use ide_core::explain::Explain;
use ide_mac_sources::draft::MessageDraft;
use ide_mac_sources::wire::{Basis, Change, MessageApp, Query, Refused as Barred};
use ide_mac_sources::words::app_name;
use serde_json::Value;
use splat_i18n::{t, tf};

use super::cards;
use super::kept::{Run, during};
use super::tools::{Answer, Refused};
use crate::automation_book::now;
use crate::hub::Hub;
use crate::mac_sources::{self as sources, Caller};
use crate::tools::for_central;

/// The most characters of a change the user is asked about.
const ASKED: usize = 20_000;

impl From<Barred> for Refused {
    fn from(why: Barred) -> Refused {
        // What the user changes in the settings, or sees there why it does not work.
        let is_of_settings = matches!(
            why,
            Barred::Caller | Barred::Standing { .. } | Barred::Layout { .. } | Barred::NotKept | Barred::Away
        );
        Refused {
            why: why.told(),
            barred: is_of_settings.then(|| (why.explain(), SettingsPage::MacSources)),
        }
    }
}

/// Puts seconds since 1970 in place of the times an agent writes under `names`, wherever they stand in `asked`.
fn read_times(asked: &mut Value, names: &[&str]) -> Result<(), Refused> {
    let Value::Object(fields) = asked else { return Ok(()) };
    for (name, value) in fields {
        match value.as_str().filter(|_| names.contains(&name.as_str())) {
            Some(written) => {
                let time = for_central::seconds(written);
                let wrong = || format!("`{name}` is a local time such as `2026-12-31 15:00`.");
                *value = time.ok_or_else(wrong)?.into();
            }
            None => read_times(value, names)?,
        }
    }
    Ok(())
}

pub(super) fn read(hub: &Hub, asked: &Value) -> Result<Answer, Refused> {
    let mut asked = asked.clone();
    read_times(&mut asked, &["from", "to", "since"])?;
    let query: Query = serde_json::from_value(asked).map_err(|error| format!("This is no such query: {error}"))?;
    let step = match query {
        Query::Events { .. } => t("Kalender gelesen"),
        Query::Reminders { .. } => t("Erinnerungen gelesen"),
        Query::Name { .. } => t("In den Kontakten nachgesehen"),
        Query::Chats { .. } | Query::Chat { .. } | Query::Messages { .. } | Query::SearchMessages { .. } => {
            t("Nachrichten gelesen")
        }
    };
    let found = sources::ask(hub, &Caller::Central, query)?;
    Ok(Answer {
        text: found.text,
        marks: super::of_rights(found.marks),
        step: Some(step.to_owned()),
    })
}

/// Has a card ask the user about a change of an event or a reminder.
pub(super) fn change(hub: &Hub, run: &Run, asked: &Value) -> Result<Answer, Refused> {
    let mut asked = asked.clone();
    read_times(&mut asked, &["begins", "ends", "due"])?;
    let change: Change = serde_json::from_value(asked).map_err(|error| format!("This is no such change: {error}"))?;
    change.check()?;
    let (basis, shown) = sources::propose(hub, &Caller::Central, &change)?;
    let text = shown.text();
    if text.chars().count() > ASKED {
        return Err("This is too long for the user to read on a card.".into());
    }
    let card = Card {
        state: CardState::Open,
        revision: 1,
        ask: CardAsk::Calendar {
            question: shown.question,
            text,
            change: serde_json::to_string(&(&change, &basis)).map_err(|error| error.to_string())?,
        },
        marks: during(hub, run, |kept| Ok(kept.history.marks()))?,
        note: String::new(),
    };
    cards::put(hub, run, card)?;
    Ok(Answer {
        text: "A card asks the user; nothing is changed before they agree. Do not repeat it.".to_owned(),
        // What stands there now came along on the card alone.
        marks: Marks::default(),
        step: None,
    })
}

/// Carries out the `change` of a card; whether nobody knows how that ended, with why it did not work.
pub(super) fn agreed(hub: &Hub, change: &str) -> Result<(), (bool, String)> {
    let (change, basis): (Change, Basis) = serde_json::from_str(change).map_err(|error| (false, error.to_string()))?;
    if hub.mac_sources().helper().is_err() {
        return Err((false, Barred::Away.explain()));
    }
    let done = sources::carry(hub, &Caller::Central, change, basis);
    done.map_err(|why| (matches!(why, Barred::Away | Barred::Unknown), why.explain()))
}

/// Writes a reply to a chat, which the user opens in its app and sends there or not.
pub(super) fn reply(hub: &Hub, run: &Run, [app, chat, text]: [&str; 3]) -> Result<Answer, Refused> {
    let app: MessageApp =
        serde_json::from_value(app.into()).map_err(|_| "`app` is `imessage` or `whatsapp`.".to_owned())?;
    let draft = sources::draft(hub, &Caller::Central, app, chat.to_owned(), text.to_owned())?;
    let entry = Said::Drafted {
        draft: draft.id.clone(),
        title: title(&draft),
    };
    during(hub, run, |kept| kept.history.add(entry, now()))?;
    Ok(Answer {
        text: "The reply waits as a draft; the user opens it in the app and sends it there or not. Nothing was sent."
            .to_owned(),
        marks: Marks::default(),
        step: None,
    })
}

/// How the user tells a reply from the others.
pub(super) fn title(draft: &MessageDraft) -> String {
    tf("Antwort an {} in {}", &[&draft.to, app_name(draft.app)])
}
