//! What a newer version adds inside an entry costs at most itself, never the entry (docs/phase-32.md, E478 and E482).

use std::collections::{BTreeMap, BTreeSet};

use ide_core::unknown::Tagged;
use ide_thread::EntryKind;
use ide_wire::capability::is_core;
use serde_json::Value;

use crate::shape::{self, Shape};
use crate::{enums, kinds, recorded};

/// What stays closed, by its method and place: how a thread comes, where a server sends a new way only to a client that
/// names it.
const CLOSED: [(&str, &str); 1] = [("feed/open", "/response/result/first/delta")];

/// A name no version has.
const NEWER: &str = "hologram";

/// Every entry the recorded messages show, as this build writes it, by its JSON.
fn entries() -> BTreeMap<String, EntryKind> {
    let mut found = BTreeMap::new();
    for text in recorded().values().flatten() {
        collect(&serde_json::from_str(text).unwrap(), &mut found);
    }
    assert!(!found.is_empty(), "no recorded message shows an entry");
    found
}

fn collect(value: &Value, found: &mut BTreeMap<String, EntryKind>) {
    if let Ok(entry) = EntryKind::known(value) {
        found.insert(serde_json::to_string(&entry).unwrap(), entry);
    }
    match value {
        Value::Object(fields) => fields.values().for_each(|value| collect(value, found)),
        Value::Array(entries) => entries.iter().for_each(|value| collect(value, found)),
        _ => {}
    }
}

/// The places of all texts inside `value`, as JSON pointers.
fn texts(value: &Value, place: &str, found: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            for (name, value) in fields {
                let name = name.replace('~', "~0").replace('/', "~1");
                texts(value, &format!("{place}/{name}"), found);
            }
        }
        Value::Array(entries) => {
            for (at, value) in entries.iter().enumerate() {
                texts(value, &format!("{place}/{at}"), found);
            }
        }
        Value::String(_) if !place.is_empty() => found.push(place.to_owned()),
        _ => {}
    }
}

#[test]
fn every_enum_inside_an_entry_is_open() {
    let mut shape = Shape::new();
    for entry in entries().values() {
        shape::join(&mut shape, shape::of(entry));
    }
    let open = enums::open_in_a_thread();
    let reached = shape.keys().filter_map(|name| name.strip_prefix("enum "));
    let closed: BTreeSet<_> = reached.filter(|name| !open.contains(name)).collect();
    assert!(
        closed.is_empty(),
        "an entry with a newer variant of {closed:?} is lost whole: read them with `ide_core::unknown::keeps_unknown` \
         and list them with `open` under `thread` in enums.rs"
    );
}

#[test]
fn a_newer_name_anywhere_inside_an_entry_leaves_the_entry_readable_and_is_kept() {
    let mut wrong = BTreeSet::new();
    for json in entries().keys() {
        let entry: Value = serde_json::from_str(json).unwrap();
        let mut places = Vec::new();
        texts(&entry, "", &mut places);
        for place in places {
            let mut newer = entry.clone();
            *newer.pointer_mut(&place).unwrap() = Value::from(NEWER);
            match EntryKind::known(&newer) {
                Ok(read) if serde_json::to_value(&read).unwrap() == newer => {}
                Ok(_) => drop(wrong.insert(format!("{place} is not kept"))),
                Err(error) => drop(wrong.insert(format!("{place}: {error}"))),
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Every answer and event of `messages` that a newer version could send with a name this one does not know in a place
/// where it reads an enum, and does not read then; by the place and the error.
pub(crate) fn lost_with_a_newer_name(messages: &BTreeMap<String, Vec<String>>) -> BTreeSet<String> {
    let calls = kinds::calls();
    let names: BTreeSet<String> = enums::all().into_iter().flat_map(|(_, variants)| variants).collect();
    let mut lost = BTreeSet::new();
    for (file, text) in (messages.iter()).flat_map(|(file, texts)| texts.iter().map(move |text| (file, text))) {
        let read = |text: &str| match file.as_str() {
            "replies" | "session_replies" => kinds::reply_to(text, &calls),
            _ => kinds::read(file, text),
        };
        let line = read(text).unwrap();
        if !line.needs.is_none_or(|subject| is_core(&subject)) {
            continue;
        }
        let message: Value = serde_json::from_str(text).unwrap();
        for place in named(&message, &names) {
            if (CLOSED.iter()).any(|(method, closed)| message["method"] == *method && place == *closed) {
                continue;
            }
            let mut newer = message.clone();
            rename(newer.pointer_mut(&place).unwrap());
            if let Err(error) = read(&newer.to_string()) {
                lost.insert(format!("{} of {}: {error}", without_numbers(&place), message["method"]));
            }
        }
    }
    lost
}

/// The places inside what `message` tells where one of `names` stands, alone or over what it carries.
fn named(message: &Value, names: &BTreeSet<String>) -> Vec<String> {
    fn search(value: &Value, place: &str, names: &BTreeSet<String>, found: &mut Vec<String>) {
        match value {
            Value::Object(fields) => {
                if fields.len() == 1 && fields.keys().all(|name| names.contains(name)) {
                    found.push(place.to_owned());
                }
                for (name, value) in fields {
                    search(value, &format!("{place}/{name}"), names, found);
                }
            }
            Value::Array(entries) => {
                for (at, value) in entries.iter().enumerate() {
                    search(value, &format!("{place}/{at}"), names, found);
                }
            }
            Value::String(text) if names.contains(text) => found.push(place.to_owned()),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for told in ["/params", "/response/result", "/response/error/data"] {
        if let Some(Value::Object(fields)) = message.pointer(told) {
            for (name, value) in fields {
                search(value, &format!("{told}/{name}"), names, &mut found);
            }
        }
    }
    found
}

/// Puts the name no version has in place of the one `value` holds.
fn rename(value: &mut Value) {
    *value = match value {
        Value::Object(fields) => Value::from_iter(fields.values().map(|carried| (NEWER, carried.clone()))),
        _ => Value::from(NEWER),
    };
}

/// `place` with every number in it as the same sign, so the entries of a list count once.
fn without_numbers(place: &str) -> String {
    let parts = place.split('/').map(|part| match part.parse::<usize>() {
        Ok(_) => "*",
        Err(_) => part,
    });
    parts.collect::<Vec<_>>().join("/")
}

#[test]
fn a_newer_name_anywhere_in_an_answer_or_an_event_of_the_core_leaves_it_readable() {
    let mut messages = recorded();
    messages.retain(|file, _| matches!(file.as_str(), "replies" | "session_replies" | "events"));
    let lost = lost_with_a_newer_name(&messages);
    assert!(
        lost.is_empty(),
        "read these enums with `ide_core::unknown::keeps_unknown` or their fields with what it has beside: {lost:#?}"
    );
}
