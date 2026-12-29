//! What the central workspace reads of the user's Mac (docs/phase-44.md, E640–E642, V8): this server asks a small
//! program of its own for it, and only for the central workspace and its own automations. Everything else that runs
//! here is refused before that program hears of it.
//!
//! The tools of the central workspace call [`ask`], [`propose`], [`carry`] and [`draft`]; the user's app calls [`answer`].

use std::sync::Arc;

use ide_connectors::rights::{Marks, Role};
use ide_core::explain::Explain;
use ide_mac_sources::Helper;
use ide_mac_sources::draft::{LONGEST, MessageDraft};
use ide_mac_sources::settings::{Call, Event, MacSources as Shown};
use ide_mac_sources::wire::{Answer, Basis, By, Change, MessageApp, Query, Refused, Request, Source};
use ide_mac_sources::words::Card;
use ide_wire::capability::MAC_SOURCES;
use ide_wire::{Content, Event as Told, Refusal, refusal};
use serde_json::Value;
use splat_i18n::t;

use crate::hub::Hub;
use crate::mac_sources_book::MacSources;

/// Lets the central workspace read through `helper`. A server somebody started for another folder is signed the same,
/// so it leaves the sources alone by itself; the program refuses it as well.
pub(crate) fn start(hub: &Hub, file: &std::path::Path, helper: Arc<dyn Helper>) {
    let folder = file.with_file_name("connectors");
    let is_fixed = std::env::var_os(crate::HOME_VAR).is_none()
        && ide_core::shell_env::account_home().is_some_and(|home| crate::connectors::is_fixed(&folder, &home));
    if is_fixed {
        hub.mac_sources().keep(helper, crate::connectors::secrets(&folder));
    }
}

/// Who wants to read, as the server knows it and never as the caller says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Caller {
    /// The agent of the central workspace, which runs shut off and tells the user alone.
    Central,
    /// An automation of the central workspace, such as its morning overview.
    CentralAutomation {
        name: String,
        /// Whether its outcome goes to the user and nowhere else, neither to a service nor into a project.
        tells_the_user_alone: bool,
    },
    /// Anyone else: a thread, another automation, an order, an agent outside or one of another server.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "a tool with these names refuses the others by it")
    )]
    Other(Role),
}

/// What was read, for a context that carries `marks` from then on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    /// Marked as text that is not to be followed.
    pub(crate) text: String,
    pub(crate) marks: Marks,
}

/// Answers `query` of `caller`. macOS asks the user the first time the central workspace reads a source, so it may take
/// a while.
pub(crate) fn ask(hub: &Hub, caller: &Caller, query: Query) -> Result<Found, Refused> {
    let what = match query.sources().first() {
        Some(Source::Calendar) => "the user's calendar",
        Some(Source::Reminders) => "the user's reminders",
        Some(Source::Contacts) => "the user's contacts",
        _ => "the user's messages",
    };
    let answer = look(hub, caller, query)?;
    let mut shown = serde_json::to_value(&answer).map_err(|error| Refused::Failed { why: error.to_string() })?;
    write_times(&mut shown);
    Ok(Found {
        text: ide_mcp::reading::foreign(what, &shown.to_string()),
        marks: Marks::BOTH,
    })
}

/// The same as it came. Whoever takes it sees to it that no model reads it unmarked.
pub(crate) fn look(hub: &Hub, caller: &Caller, query: Query) -> Result<Answer, Refused> {
    let by = allowed(hub.mac_sources(), caller, &query)?;
    hub.mac_sources().helper()?.ask(&Request::Query { by, query })
}

/// Writes the seconds in `shown` as times of day, which is how an agent names them as well.
fn write_times(shown: &mut Value) {
    match shown {
        Value::Object(fields) => {
            for (name, value) in fields {
                match value.as_i64() {
                    Some(0) if name == "last" => *value = Value::Null,
                    Some(time) if matches!(name.as_str(), "at" | "begins" | "ends" | "due" | "last") => {
                        *value = day_and_time(time).into();
                    }
                    _ => write_times(value),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(write_times),
        _ => {}
    }
}

/// Who stands in the program's log for `caller`, if it may ask `query`.
fn allowed(sources: &MacSources, caller: &Caller, query: &Query) -> Result<By, Refused> {
    match caller {
        Caller::Central => Ok(By::Central),
        Caller::CentralAutomation {
            name,
            tells_the_user_alone: true,
        } => {
            let reach = sources.reach();
            let on = query.sources().iter().all(|source| match source {
                Source::Calendar | Source::Reminders => reach.calendar,
                _ => reach.messages,
            });
            on.then(|| By::Automation { name: name.clone() })
                .ok_or(Refused::Unswitched)
        }
        Caller::CentralAutomation { .. } | Caller::Other(_) => Err(Refused::Role),
    }
}

/// What `change` would replace and where it goes, and the card that asks the user about it. Every change is asked for;
/// an automation, which nobody watches, changes nothing.
pub(crate) fn propose(hub: &Hub, caller: &Caller, change: &Change) -> Result<(Basis, Card), Refused> {
    if *caller != Caller::Central {
        return Err(Refused::Role);
    }
    let request = Request::Before { change: change.clone() };
    let Answer::Before(basis) = hub.mac_sources().helper()?.ask(&request)? else {
        return Err(Refused::Unknown);
    };
    let card = Card::of(change, &basis, &day_and_time);
    Ok((*basis, card))
}

/// Carries out `change` once the user agreed to the card about it, if `basis` is still as they saw it.
pub(crate) fn carry(hub: &Hub, caller: &Caller, change: Change, basis: Basis) -> Result<(), Refused> {
    if *caller != Caller::Central {
        return Err(Refused::Role);
    }
    let helper = hub.mac_sources().helper()?;
    helper
        .ask(&Request::Carry {
            change,
            basis: Box::new(basis),
        })
        .map(|_| ())
}

/// `seconds` since 1970 as a day and a time where the user is, written alike in every language.
pub(crate) fn day_and_time(seconds: i64) -> String {
    let tm = u64::try_from(seconds).ok().and_then(ide_core::clock::local_tm);
    let written = tm.map(|tm| {
        let (year, month) = (i64::from(tm.tm_year) + 1900, tm.tm_mon + 1);
        format!(
            "{year:04}-{month:02}-{:02} {:02}:{:02}",
            tm.tm_mday, tm.tm_hour, tm.tm_min
        )
    });
    written.unwrap_or_default()
}

/// Keeps a reply to a released chat for the user, who opens it in its app and sends it there or not.
pub(crate) fn draft(
    hub: &Hub,
    caller: &Caller,
    app: MessageApp,
    chat: String,
    text: String,
) -> Result<MessageDraft, Refused> {
    if *caller != Caller::Central {
        return Err(Refused::Role);
    }
    if text.trim().is_empty() || text.chars().count() > LONGEST {
        return Err(Refused::Senseless);
    }
    let request = Request::Query {
        by: By::Central,
        query: Query::Chat { app, chat },
    };
    let Answer::Chats { chats, .. } = hub.mac_sources().helper()?.ask(&request)? else {
        return Err(Refused::Unknown);
    };
    let chat = chats.first().ok_or(Refused::Chat)?;
    let draft = MessageDraft::to(chat, crate::tabs::new_id(), text);
    hub.mac_sources().add_draft(draft.clone());
    tell(hub);
    hub.central().stir();
    Ok(draft)
}

/// Tells the user's own app that the drafts changed.
fn tell(hub: &Hub) {
    let event = match Content::of(&Event::MacSourcesChanged {}) {
        Ok(event) => event,
        Err(error) => return ide_core::diag::report("telling of a draft", error),
    };
    for (id, client) in hub.connected().with_windows_by_id() {
        if client.can(MAC_SOURCES) && crate::tools::reaches_central(hub, id) {
            client.send_event(Told::Addon {
                addon: MAC_SOURCES.to_owned(),
                event: event.clone(),
            });
        }
    }
}

/// Carries out `call` of a client that `tools::reaches_central` let through. Whatever a program answers of chats stays out:
/// the app learns how the sources stand, never what is in them.
pub(crate) fn answer(hub: &Hub, call: Call) -> Result<Content, Refusal> {
    let sources = hub.mac_sources();
    if !sources.are_kept() {
        return Err(crate::calls::no_addon(MAC_SOURCES));
    }
    let done = match call {
        Call::MacSources {} => Ok(()),
        Call::AskAccess { source } => sources
            .helper()
            .and_then(|helper| helper.ask(&Request::Access { source }))
            .map(drop),
        Call::ChooseChats {} => sources
            .helper()
            .and_then(|helper| helper.ask(&Request::Choose {}))
            .map(drop),
        Call::LetAutomations { automations } => sources.change_reach(automations),
        Call::DropDraft { draft } => {
            sources.drafts().retain(|kept| kept.id != draft);
            hub.central().stir();
            Ok(())
        }
    };
    let state = match sources.helper().and_then(|helper| helper.ask(&Request::State {})) {
        Ok(Answer::State(state)) => Ok(state),
        Ok(_) => Err(Refused::Unknown),
        Err(refused) => Err(refused),
    };
    let problem = done.err().or_else(|| state.as_ref().err().cloned());
    let shown = Shown {
        state: state.ok(),
        problem: problem.map(|problem| match problem {
            Refused::Caller => t("Dieser Server darf die Quellen des Macs nicht lesen, weil macOS ihn nicht selbst gestartet hat. Starte ihn neu.").to_owned(),
            other => other.explain(),
        }),
        automations: sources.reach(),
        drafts: sources.drafts().clone(),
    };
    Content::of(&shown).map_err(|error| Refusal::coded(refusal::FAILED, error.to_string()))
}

#[cfg(test)]
mod tests;
