//! What a release put on the wire is still read by every later one, and no message changes its shape unnoticed
//! (docs/phase-32.md, E484). A folder holds messages as they cross the wire, one file per kind ([`kinds::KINDS`]) and
//! one message per line, and in `shape.json` the fields and variants all of them have. Folder 6 is that of protocol 6,
//! the first that is promised to stay; a release that added something has a folder of its own with what it added (6.1,
//! 6.2 and so on).
//!
//! # Changing the protocol
//!
//! 1. Never rename, remove or retype what a release sent, and neither ask for a field it may leave out nor leave out one
//!    it needs; `shape.json` has that and the largest number of each field. Add a field or variant that a peer may skip,
//!    or name a capability in `crates/ide-wire-types/src/capability.rs` and send the new thing only to a peer that has
//!    the name; list it in `added.rs` with the one or the other.
//! 2. Add a message that shows it as a line of its file in the newest folder. Where that folder is released, which
//!    `released.txt` tells, make the next one; it needs no files but those with new lines.
//! 3. Run these tests with `RECORD_SHAPE=1`, which writes the newest folder's `shape.json`, and commit all of it.
//!
//! The number of the protocol rises only where the envelope or the handshake breaks.
//!
//! # Releasing it
//!
//! `make deploy` adds the checksums of the newest folder to `released.txt` in the commit that raises the version, if
//! they are not there yet. From then on `make lint` and the next deploy fail when a file of the folder changes, joins or
//! goes. `cargo xtask versions --freeze` does the same by hand.

#![expect(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

mod added;
mod added_assisting;
mod added_automating;
mod added_mac;
mod added_moving;
mod entries;
mod enums;
mod foreign;
mod kinds;
mod shape;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use added::{Tie, added};
use ide_core::json::LARGEST_NUMBER;
use ide_wire::capability::{
    ACCOUNTS, AUTOMATIONS, CENTRAL, CI, CLOUD, CONNECTORS, Capabilities, EVENTS, MAC_CONTROL, MAC_SOURCES, ORDERS,
    PHONE, SERVERS, TOOLS, WINDOW,
};
use kinds::KINDS;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use shape::{Form, Shape};

const SHAPE: &str = "shape.json";

/// The variants that never stand in a message: a field that holds the first is left out, the server alone makes the
/// second, the third only waits on an iPhone, and the methods of the others read as the commands of the same name.
const LEFT_OUT: [(&str, &str); 7] = [
    ("Device", "mac"),
    ("Command", "join"),
    ("Action", "say"),
    ("HandleCall", "is_ended"),
    ("HandleCall", "is_ready"),
    ("HandleCall", "set_effort"),
    ("HandleCall", "set_permission_mode"),
];

/// What both sides name and the shape of all messages, as a folder keeps it.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Recorded {
    capabilities: BTreeSet<String>,
    shape: Shape,
}

fn home() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/protocol")
}

/// The names of the folders, the oldest first.
fn folders() -> Vec<String> {
    let mut folders: Vec<_> = (std::fs::read_dir(home()).unwrap().map(Result::unwrap))
        .filter(|entry| entry.file_type().unwrap().is_dir())
        .map(|entry| entry.file_name().into_string().unwrap())
        .filter(|name| name.starts_with(|first: char| first.is_ascii_digit()))
        .collect();
    folders.sort_by_key(|name| -> Vec<u32> { name.split('.').map(|part| part.parse().unwrap()).collect() });
    folders
}

/// Whether `folder` is listed in `released.txt`, so nothing in it may change.
fn is_released(folder: &str) -> bool {
    let listed = std::fs::read_to_string(home().join("released.txt")).unwrap();
    listed.lines().any(|line| line.contains(&format!("  {folder}/")))
}

/// The messages of each file of `folder`, one per line.
fn recorded_in(folder: &str) -> BTreeMap<String, Vec<String>> {
    (std::fs::read_dir(home().join(folder)).unwrap().map(Result::unwrap))
        .filter(|file| file.file_name() != SHAPE)
        .map(|file| {
            let text = std::fs::read_to_string(file.path()).unwrap();
            let lines = text.lines().map(|line| line.trim_end_matches(','));
            let messages: Vec<_> = (lines.filter(|line| !matches!(*line, "[" | "]")).map(str::to_owned)).collect();
            assert!(!messages.is_empty(), "{}", file.path().display());
            let kind = file.path().file_stem().unwrap().to_string_lossy().into_owned();
            (kind, messages)
        })
        .collect()
}

/// The messages of each kind in all folders.
fn recorded() -> BTreeMap<String, Vec<String>> {
    let mut all: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for folder in folders() {
        for (kind, messages) in recorded_in(&folder) {
            all.entry(kind).or_default().extend(messages);
        }
    }
    all
}

/// What of `was` is missing from or different in `is`, by its place; what `is` has beyond that is fine.
fn lost(was: &Value, is: &Value, place: &str, found: &mut Vec<String>) {
    match (was, is) {
        (Value::Object(was), Value::Object(is)) => {
            for (name, was) in was {
                let is = is.get(name).unwrap_or(&Value::Null);
                lost(was, is, &format!("{place}.{name}"), found);
            }
        }
        (Value::Array(was), Value::Array(is)) if was.len() == is.len() => {
            for (at, (was, is)) in was.iter().zip(is).enumerate() {
                lost(was, is, &format!("{place}[{at}]"), found);
            }
        }
        _ if was == is => {}
        _ => found.push(format!("{place} was {was} and is {is}")),
    }
}

#[test]
fn every_message_of_every_release_is_read_and_written_again() {
    let mut wrong = Vec::new();
    for folder in folders() {
        for (file, messages) in recorded_in(&folder) {
            for text in messages {
                let was: Value = serde_json::from_str(&text).unwrap();
                let mut found = Vec::new();
                match kinds::read(&file, &text) {
                    Ok(line) => lost(&was, &line.written, "", &mut found),
                    Err(error) => found.push(error),
                }
                wrong.extend((found.iter()).map(|found| format!("{folder}/{file}.json: {found}\n  in {text:.200}")));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "what a release wrote must stay readable as it was meant:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn there_are_recorded_messages_of_every_kind() {
    let files: BTreeSet<_> = recorded().into_keys().collect();
    let kinds: BTreeSet<_> = KINDS.iter().map(|(name, _)| (*name).to_owned()).collect();
    assert_eq!(files, kinds);
}

/// Capabilities whose peers all name the second too, which is older.
const BESIDE: &[(&str, &str)] = &[(CENTRAL, AUTOMATIONS)];

fn all_capabilities() -> Capabilities {
    Capabilities::core().with(&[
        EVENTS,
        ORDERS,
        PHONE,
        WINDOW,
        CI,
        CLOUD,
        ACCOUNTS,
        AUTOMATIONS,
        CONNECTORS,
        CENTRAL,
        SERVERS,
        MAC_SOURCES,
        MAC_CONTROL,
        TOOLS,
    ])
}

#[test]
fn a_peer_gets_nothing_that_hangs_on_a_name_it_lacks() {
    let all = all_capabilities();
    let messages = recorded();
    let added = added();
    for lacking in all.names() {
        let guarded: Vec<_> = (added.iter())
            .filter(|(.., tie)| matches!(tie, Tie::Guarded(name) if *name == lacking))
            .collect();
        for (file, texts) in &messages {
            for text in texts {
                let line = kinds::read(file, text).unwrap();
                let names = |needs: &str| needs == lacking || BESIDE.contains(&(needs, lacking));
                if line.needs.as_deref().is_some_and(names) {
                    continue;
                }
                for (of, name, _) in &guarded {
                    let holds = has(&line.shape, of, name);
                    assert!(
                        !holds,
                        "a peer without {lacking} gets `{name}` of {of}: move it into a message of that name's subject, \
                         or let it be skipped\n  in {text:.200}"
                    );
                }
            }
        }
    }
    for (file, texts) in &messages {
        for text in texts {
            if let Some(needs) = kinds::read(file, text).unwrap().needs {
                let is_known = all.can(&needs) || needs.contains('.');
                assert!(is_known, "nobody names {needs}, which this needs: {text:.200}");
            }
        }
    }
}

/// The server refuses its own folder by what `folder` says, so a call that carries one must say it.
#[test]
fn every_call_about_orders_says_which_folder_it_is_about() {
    for text in &recorded()["orders_calls"] {
        let call: ide_leitstand::wire::Call = serde_json::from_str(text).unwrap();
        let written: Value = serde_json::from_str(text).unwrap();
        let params = &written["params"];
        let carried = (params["folder"].as_str()).or_else(|| params["launch"]["folder"].as_str());
        assert_eq!(
            call.folder().map(|folder| folder.to_str().unwrap()),
            carried,
            "{text:.200}"
        );
    }
}

/// The shape of everything recorded as this build writes it.
fn current() -> Recorded {
    let mut shape = Shape::new();
    for (file, messages) in recorded() {
        for text in messages {
            if let Ok(line) = kinds::read(&file, &text) {
                shape::join(&mut shape, line.shape);
            }
        }
    }
    Recorded {
        capabilities: all_capabilities().names().map(str::to_owned).collect(),
        shape,
    }
}

/// `recorded` as JSON with a line for each type, so a change of one shows as a change of its line.
fn text(recorded: &Recorded) -> String {
    let types: Vec<_> = (recorded.shape.iter())
        .map(|(of, names)| format!("{}:{}", Value::from(of.as_str()), serde_json::to_string(names).unwrap()))
        .collect();
    let capabilities = serde_json::to_string(&recorded.capabilities).unwrap();
    format!(
        "{{\"capabilities\":{capabilities},\n\"shape\":{{\n{}\n}}}}\n",
        types.join(",\n")
    )
}

/// Whether `shape` has `name` in `of`, a field or variant, or a type of a field's values as `name: type`.
fn has(shape: &Shape, of: &str, name: &str) -> bool {
    let (name, kind) = name
        .split_once(": ")
        .map_or((name, None), |(name, kind)| (name, Some(kind)));
    let form = shape.get(of).and_then(|names| names.get(name));
    form.is_some_and(|form| kind.is_none_or(|kind| form.kinds.contains(kind)))
}

/// What `is` takes in a field otherwise than `was`.
fn otherwise(was: &Shape, is: &Shape, added: &[(&str, &str, Tie)]) -> Vec<String> {
    let mut changed = Vec::new();
    for (of, names) in was {
        for (name, was) in names {
            let Some(is) = is.get(of).and_then(|names| names.get(name)) else {
                continue;
            };
            if was.required != is.required {
                let now = if is.required { "must be there" } else { "may be missing" };
                changed.push(format!(
                    "`{name}` of {of} {now} now, which released peers see otherwise"
                ));
            }
            changed.extend(
                was.kinds
                    .difference(&is.kinds)
                    .map(|kind| format!("`{name}` of {of} is no {kind} any more")),
            );
            for kind in is.kinds.difference(&was.kinds) {
                let is_listed = (added.iter()).any(|entry| entry.0 == of && entry.1 == format!("{name}: {kind}"));
                if !was.kinds.is_empty() && !is_listed {
                    changed.push(format!(
                        "`{name}` of {of} may be {kind} now, which added.rs does not list"
                    ));
                }
            }
            if was.largest.is_some() && was.largest != is.largest {
                let (was, is) = (was.largest, is.largest);
                changed.push(format!(
                    "the largest number in `{name}` of {of} was {was:?} and is {is:?}"
                ));
            }
        }
    }
    changed
}

/// What `is` has that `was` has not, as the type and the name.
fn beyond(is: &Shape, was: &Shape) -> BTreeSet<(String, String)> {
    is.iter()
        .flat_map(|(of, names)| names.keys().map(move |name| (of.clone(), name.clone())))
        .filter(|(of, name)| !has(was, of, name))
        .collect()
}

/// Why `is` may not follow the release that recorded `was`.
fn broken(was: &Recorded, is: &Recorded, added: &[(&str, &str, Tie)]) -> Vec<String> {
    let mut broken = Vec::new();
    for (of, name) in beyond(&was.shape, &is.shape) {
        broken.push(format!("{of} has `{name}` no more, which released peers send and read"));
    }
    for gone in was.capabilities.difference(&is.capabilities) {
        broken.push(format!(
            "{gone} is named no more, so released peers stop using what hangs on it"
        ));
    }
    for (of, name) in beyond(&is.shape, &was.shape) {
        match added
            .iter()
            .find(|entry| (entry.0, entry.1) == (of.as_str(), name.as_str()))
        {
            None => broken.push(format!("{of} has `{name}` now, which added.rs does not list")),
            Some((.., Tie::Guarded(guard))) if !is.capabilities.contains(*guard) => {
                broken.push(format!("{of} has `{name}` now under {guard}, which nobody names"));
            }
            Some((.., Tie::Guarded(guard))) if was.capabilities.contains(*guard) => {
                broken.push(format!(
                    "{of} has `{name}` now under {guard}, which released peers without it name too"
                ));
            }
            Some(_) => {}
        }
    }
    broken.extend(otherwise(&was.shape, &is.shape, added));
    broken
}

#[test]
fn the_shape_of_a_released_message_only_grows_by_what_is_tied() {
    let current = current();
    let folders = folders();
    let read = |folder: &String| -> Recorded {
        serde_json::from_slice(&std::fs::read(home().join(folder).join(SHAPE)).unwrap()).unwrap()
    };
    if let Some(released) = folders.iter().rev().find(|folder| is_released(folder)) {
        let broken = broken(&read(released), &current, &added());
        assert!(
            broken.is_empty(),
            "this does not fit the release of folder {released}; how to change the protocol is told at the top of \
             {}:\n{}",
            file!(),
            broken.join("\n")
        );
    }
    let newest = folders.last().unwrap();
    if !is_released(newest) && std::env::var_os("RECORD_SHAPE").is_some() {
        std::fs::write(home().join(newest).join(SHAPE), text(&current)).unwrap();
        return;
    }
    let recorded = read(newest);
    let is: Vec<_> = beyond(&current.shape, &recorded.shape).into_iter().collect();
    let was: Vec<_> = beyond(&recorded.shape, &current.shape).into_iter().collect();
    assert!(
        recorded == current,
        "the messages have {is:?} now and {was:?} no more, and other fields: {:?}. {}",
        otherwise(&recorded.shape, &current.shape, &[]),
        if is_released(newest) {
            format!(
                "Folder {newest} is released, so make the next one as told at the top of {}.",
                file!()
            )
        } else {
            "Is that meant? Then run this test with RECORD_SHAPE=1.".to_owned()
        }
    );
}

#[test]
fn a_release_is_followed_by_additions_alone_and_each_is_tied() {
    let recorded = |capabilities: &[&str], fields: &[&str]| Recorded {
        capabilities: capabilities.iter().map(|name| (*name).to_owned()).collect(),
        shape: Shape::from([(
            "Tab".to_owned(),
            fields
                .iter()
                .map(|name| ((*name).to_owned(), Form::default()))
                .collect(),
        )]),
    };
    let was = recorded(&["tab"], &["title"]);
    let now = recorded(&["tab", "hologram"], &["title", "depth"]);
    let tied = |tie| broken(&was, &now, &[("Tab", "depth", tie)]).len();
    assert_eq!(broken(&was, &now, &[]).len(), 1, "a new field needs its line");
    assert_eq!(tied(Tie::Skippable), 0);
    assert_eq!(tied(Tie::Guarded("hologram")), 0);
    assert_eq!(
        tied(Tie::Guarded("tab")),
        1,
        "a released peer names it without the field"
    );
    assert_eq!(tied(Tie::Guarded("depth")), 1, "nobody names it");
    let both: &[_] = &[("Tab", "depth", Tie::Skippable), ("Tab", "title", Tie::Skippable)];
    assert_eq!(
        broken(&was, &recorded(&["tab"], &["depth"]), both).len(),
        1,
        "a field never goes"
    );
    assert_eq!(
        broken(&was, &recorded(&[], &["title"]), both).len(),
        1,
        "a name never goes"
    );
}

#[test]
fn a_released_field_keeps_whether_it_must_be_there_its_types_and_its_largest_number() {
    let recorded = |required: bool, kinds: &[&str], largest: u64| Recorded {
        capabilities: BTreeSet::new(),
        shape: Shape::from([(
            "Tab".to_owned(),
            BTreeMap::from([(
                "depth".to_owned(),
                Form {
                    required,
                    kinds: kinds.iter().map(|kind| (*kind).to_owned()).collect(),
                    largest: Some(largest),
                },
            )]),
        )]),
    };
    let was = recorded(true, &["integer"], 255);
    let count = |is: &Recorded, added: &[(&str, &str, Tie)]| broken(&was, is, added).len();
    assert_eq!(count(&recorded(true, &["integer"], 255), &[]), 0);
    assert_eq!(count(&recorded(false, &["integer"], 255), &[]), 1);
    assert_eq!(
        count(&recorded(true, &["string"], 255), &[]),
        2,
        "one type went and one came"
    );
    assert_eq!(count(&recorded(true, &["integer"], 65535), &[]), 1);
    let more = recorded(true, &["integer", "string"], 255);
    assert_eq!(count(&more, &[]), 1);
    assert_eq!(count(&more, &[("Tab", "depth: string", Tie::Skippable)]), 0);
}

#[test]
fn the_shape_tells_what_a_reader_takes_in_a_field() {
    #[derive(Serialize, Deserialize)]
    struct Hologram {
        depth: u8,
        #[serde(default)]
        names: Vec<String>,
        shade: Option<f64>,
    }
    let hologram = Hologram {
        depth: 3,
        names: vec!["a".to_owned()],
        shade: None,
    };
    let shape = shape::of(&vec![hologram]);
    let form = |name: &str| shape["Hologram"][name].clone();
    let expected = |required, kind: &str, largest| Form {
        required,
        kinds: BTreeSet::from([kind.to_owned()]),
        largest,
    };
    assert_eq!(form("depth"), expected(true, "integer", Some(255)));
    assert_eq!(form("names"), expected(false, "array of string", None));
    assert_eq!(form("shade"), Form::default());
}

/// The places in `value` of numbers that not every client reads exactly.
fn too_large(value: &Value, place: &str, found: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            for (name, value) in fields {
                too_large(value, &format!("{place}.{name}"), found);
            }
        }
        Value::Array(entries) => {
            for (at, value) in entries.iter().enumerate() {
                too_large(value, &format!("{place}[{at}]"), found);
            }
        }
        Value::Number(number)
            if number
                .as_f64()
                .is_none_or(|number| number.abs() > LARGEST_NUMBER as f64) =>
        {
            found.push(format!("{place} is {number}"));
        }
        _ => {}
    }
}

#[test]
fn no_number_is_larger_than_every_client_reads_exactly() {
    let mut found = Vec::new();
    for (file, messages) in recorded() {
        for text in messages {
            too_large(&serde_json::from_str(&text).unwrap(), &file, &mut found);
        }
    }
    assert!(found.is_empty(), "above {LARGEST_NUMBER}: {found:#?}");
}

#[test]
fn what_is_listed_as_added_is_there() {
    let shape = current().shape;
    for (of, name, _) in added() {
        assert!(has(&shape, of, name), "no recorded message shows `{name}` of {of}");
    }
}

#[test]
fn every_variant_stands_in_a_recorded_message() {
    let shape = current().shape;
    let enums = enums::all();
    for (name, all) in &enums {
        let shown: BTreeSet<_> = shape
            .get(&format!("enum {name}"))
            .into_iter()
            .flat_map(|names| names.keys().cloned())
            .collect();
        let left_out = |variant: &str| LEFT_OUT.contains(&(*name, variant));
        let missing: Vec<_> = (all.difference(&shown)).filter(|variant| !left_out(variant)).collect();
        assert!(
            missing.is_empty(),
            "no recorded message shows {missing:?} of {name}: add one to the newest folder as told at the top of {}",
            file!()
        );
    }
    let listed: BTreeSet<_> = enums.iter().map(|(name, _)| *name).chain(["Result"]).collect();
    let shown = shape.keys().filter_map(|name| name.strip_prefix("enum "));
    let unlisted: Vec<_> = shown.filter(|name| !listed.contains(name)).collect();
    assert!(
        unlisted.is_empty(),
        "list these in enums.rs, so a new variant of theirs is noticed: {unlisted:?}"
    );
}
