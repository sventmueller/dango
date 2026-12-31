//! What the central agent reads from the services the user released to it (docs/phase-43.md, E625; docs/phase-42.md,
//! E611, column “Zentrale”): it only reads, and words that others may see leave after the user's yes on a card, unless
//! the user said them themself.

use ide_central::wire::{Card, CardAsk, CardState, Marks, Said, SettingsPage};
use ide_central::words::stand_in;
use ide_connectors::desk::{Desk, NotUsed, Reach, Wanted};
use ide_connectors::mcp;
use ide_connectors::recipe::{Class, Field};
use ide_connectors::rights::{self, Ask, Role, Setting};
use ide_mcp::reading::foreign;
use serde_json::{Value, json};
use splat_i18n::{t, tf};

use super::kept::{self, Run, during};
use super::tools::{Answer, Refused};
use super::{FOREIGN, of_rights, rights_of};
use crate::hub::Hub;
use crate::limited::files::start;

/// The most of a service's answer that is kept, in bytes.
const ANSWER: usize = 60_000;
/// The most the user is asked about, in characters.
const ASKED: usize = 20_000;

/// The connections the user released, by their ids.
pub(super) fn released(hub: &Hub, desk: &Desk) -> Result<Vec<String>, Refused> {
    let visible = kept::with(hub, |kept| Ok(kept.sources.chosen().connections.clone())).map_err(|why| why.reason)?;
    let all = desk.list().connections.into_iter().map(|connection| connection.id);
    Ok(all.filter(|id| visible.holds(id)).collect())
}

pub(super) fn find(hub: &Hub, query: &str, connection: Option<&str>) -> Result<(String, Marks), Refused> {
    let desk = hub.connectors().desk().ok_or("This server has no connectors.")?;
    let released = released(hub, desk)?;
    if released.is_empty() {
        let none = "The user released no service to you. They do that in the settings.";
        if desk.list().connections.is_empty() {
            return Ok((none.to_owned(), Marks::default()));
        }
        let told = t("Für die Zentrale ist kein verbundener Dienst freigegeben.").to_owned();
        return Err(Refused {
            why: none.to_owned(),
            barred: Some((told, SettingsPage::Central)),
        });
    }
    let found = desk.search_in(Reach::Released(&released), query, connection);
    let named = released.iter().filter_map(|id| desk.get(id));
    let names: Vec<Value> = named
        .map(|one| json!({"connection": one.name, "state": one.state}))
        .collect();
    // The services themselves describe their actions.
    let marks = if found.is_empty() { Marks::default() } else { FOREIGN };
    let actions = found.iter().map(|found| {
        json!({
            "connection": found.connection,
            "action": found.action.name,
            "description": found.action.description,
            "arguments": found.action.schema,
            "only_reads": found.action.class == Class::Read,
            "use_with": match found.action.class {
                Class::Read => "use_connector",
                Class::Write => "write_mail or write_entry",
                Class::Delete => "nothing, as only the user does this",
            },
        })
    });
    let shown = json!({"connections": names, "actions": actions.collect::<Vec<Value>>()});
    let text = serde_json::to_string_pretty(&shown).unwrap_or_default();
    Ok((foreign("the connected services", &text), marks))
}

fn told(why: NotUsed) -> Refused {
    match why {
        NotUsed::Refused(said) => format!("The service refused.\n{}", foreign("its answer", &said)).into(),
        why => why.to_string().into(),
    }
}

pub(super) fn want(hub: &Hub, named: (&str, &str), arguments: Value, marks: Marks) -> Result<Wanted, Refused> {
    prepared(hub, named, arguments, marks).map_err(told)
}

/// The same, saying why not as the services do.
pub(super) fn prepared(hub: &Hub, named: (&str, &str), arguments: Value, marks: Marks) -> Result<Wanted, NotUsed> {
    let missing = |why: &str| NotUsed::Missing(why.to_owned());
    let desk = (hub.connectors().desk()).ok_or_else(|| missing("This server has no connectors."))?;
    let released = released(hub, desk).map_err(|refused| NotUsed::Missing(refused.why))?;
    // The log of uses has no project to name but the workspace's own.
    let place = hub.central().sealed();
    let place = place.ok_or_else(|| missing("The server is not ready."))?;
    let caller = (Role::Central, place.as_path(), rights_of(marks));
    desk.want_in(caller, Reach::Released(&released), named, arguments)
}

/// Whether the user said themself all that `wanted` tells others.
fn is_said(wanted: &Wanted, said: Option<&str>) -> bool {
    let Some(said) = said else { return false };
    let plain = |name: &str, value: &Value| match wanted.action.fields.get(name) {
        Some(field) => !matches!(field, Field::Text | Field::Others | Field::Address),
        None => value.is_number() || value.is_boolean(),
    };
    stand_in(&wanted.arguments, said, plain)
}

pub(super) fn carry_out(hub: &Hub, run: &Run, named: (&str, &str), arguments: Value) -> Result<Answer, Refused> {
    let (said, marks) = during(hub, run, |kept| Ok((kept.history.last_input(), kept.history.marks())))?;
    let wanted = want(hub, named, arguments, marks)?;
    match rights::ask(Role::Central, &wanted.used) {
        Ask::Refused(why) => return Err(why.into()),
        Ask::Never => {}
        Ask::Once(_) | Ask::EveryTime => {
            let said = said.as_ref().map(|said| said.text.as_str());
            if wanted.used.setting == Setting::Asks || !is_said(&wanted, said) {
                return ask(hub, run, &wanted, marks);
            }
        }
    }
    let marks = of_rights(wanted.marks());
    // Before the answer is there, so that none is ever known without its marks.
    during(hub, run, |kept| kept.history.mark(marks))?;
    let text = answer(hub, &wanted)?;
    Ok(Answer {
        text: foreign(&format!("the service {}", wanted.connection.name), &text),
        marks,
        step: Some(tf("{} gelesen", &[&wanted.connection.name])),
    })
}

/// Has a card ask the user, who sees all that would be sent and to whom.
fn ask(hub: &Hub, run: &Run, wanted: &Wanted, marks: Marks) -> Result<Answer, Refused> {
    let arguments = serde_json::to_string_pretty(&wanted.arguments).unwrap_or_default();
    if arguments.chars().count() > ASKED {
        return Err(format!(
            "The user is only asked about what they can read whole, of at most {ASKED} characters. Send less at once."
        )
        .into());
    }
    let card = Card {
        state: CardState::Open,
        revision: 1,
        ask: CardAsk::Search {
            connection: wanted.connection.name.clone(),
            action: wanted.action.name.clone(),
            target: wanted.used.target.clone(),
            arguments,
            connection_id: Some(wanted.connection.id.clone()),
            mark: Some(wanted.mark()),
        },
        marks,
        note: String::new(),
    };
    super::cards::put(hub, run, card)?;
    Ok(Answer {
        text: "A card waits for the user, as others can see what this sends. Do not repeat it; you hear of the result once they agreed.".to_owned(),
        marks: Marks::default(),
        step: None,
    })
}

fn answer(hub: &Hub, wanted: &Wanted) -> Result<String, Refused> {
    let desk = hub.connectors().desk().ok_or("This server has no connectors.")?;
    let outcome = desk.carry_out(wanted, t("Zentrale")).map_err(told)?;
    let texts = outcome.parts.into_iter().map(|part| match part {
        mcp::Part::Text(text) => text,
        mcp::Part::Picture { .. } => "[a picture, which you cannot see]".to_owned(),
    });
    // The rest goes into no file, where every program could read it.
    let text = start(&texts.collect::<Vec<_>>().join("\n"), ANSWER);
    if outcome.failed {
        Err(foreign("the service's answer", &text).into())
    } else {
        Ok(text)
    }
}

/// Notes in the log of uses that the user turned down the search `card` asked for, if it is one.
pub(super) fn declined(hub: &Hub, card: &Card) {
    let CardAsk::Search {
        action,
        arguments,
        connection_id: Some(connection),
        ..
    } = &card.ask
    else {
        return;
    };
    let Some(desk) = hub.connectors().desk() else { return };
    let sent = serde_json::from_str(arguments).map_err(|error| error.to_string());
    let wanted =
        sent.and_then(|sent| prepared(hub, (connection, action), sent, card.marks).map_err(|why| why.to_string()));
    match wanted {
        Ok(wanted) => desk.decline(&wanted, t("Zentrale")),
        Err(why) => ide_core::diag::report("noting a search the user turned down", why),
    }
}

/// Carries out the search the user agreed to on a card, as it stands there; the entry with what it brought.
pub(super) fn agreed(hub: &Hub, card: u64, ask: &Card) -> Result<(Said, Marks), Refused> {
    let CardAsk::Search {
        action,
        target,
        arguments,
        connection_id,
        mark,
        ..
    } = &ask.ask
    else {
        return Err(t("Diese Karte kennt der Server nicht.").into());
    };
    let changed =
        || t("Die Verbindung oder die Aktion hat sich geändert, seit diese Karte entstand. Es wurde nichts gesendet.");
    let (Some(connection), Some(mark)) = (connection_id, mark) else {
        return Err(changed().into());
    };
    let sent: Value = serde_json::from_str(arguments).map_err(|error| error.to_string())?;
    let wanted = want(hub, (connection, action), sent, ask.marks)?;
    if let Ask::Refused(why) = rights::ask(Role::Central, &wanted.used) {
        return Err(why.into());
    }
    if wanted.connection.id != *connection || wanted.mark() != *mark {
        return Err(changed().into());
    }
    if wanted.used.target != *target {
        return Err(t("Das Ziel dieser Anfrage hat sich geändert. Sie wurde nicht gesendet.").into());
    }
    let marks = of_rights(wanted.marks());
    let text = answer(hub, &wanted)?;
    let found = Said::Found {
        card,
        connection: wanted.connection.name.clone(),
        text,
    };
    Ok((found, marks))
}
