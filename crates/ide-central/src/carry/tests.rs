use std::sync::Arc;

use serde_json::{Map, Value, json};

use super::*;
use crate::drafts::{Drafts, Names};
use crate::history::History;
use crate::memory::Memory;
use crate::seal::new_key;
use crate::sources::Sources;
use crate::wire::{
    Card, CardAsk, CardState, Draft, DraftKind, DraftState, Marks, Operator, Said, TalkEntry, VisibleConnections,
};

const NOW: u64 = 1_700_000_000;
const BOTH: Marks = Marks {
    private: true,
    foreign: true,
};

struct Place {
    folder: ide_core::testing::Scratch,
    key: String,
}

impl Place {
    fn new() -> Place {
        Place {
            folder: ide_core::testing::scratch("central-carry"),
            key: new_key().unwrap(),
        }
    }

    fn vault(&self) -> Vault {
        Vault::open(self.folder.path().to_owned(), &self.key).unwrap()
    }
}

fn settings() -> Settings {
    Settings {
        central: "c".into(),
        on: true,
        quiet: None,
    }
}

fn draft(id: &str) -> Draft {
    Draft {
        id: id.into(),
        revision: 1,
        kind: DraftKind::Mail,
        state: DraftState::Open,
        connection: "k".into(),
        connection_name: "Mail".into(),
        action: "send_mail".into(),
        action_title: "Mail senden".into(),
        target: "mail.example".into(),
        to: vec!["ann@example.com".into()],
        subject: None,
        text: format!("words of {id}"),
        arguments: Map::new(),
        takes_files: true,
        attachments: vec![],
        by_ai: true,
        marks: BOTH,
        note: String::new(),
        at: NOW,
    }
}

fn card(state: CardState) -> Said {
    Said::Card(Card {
        state,
        revision: 1,
        ask: CardAsk::Search {
            connection: "Web".into(),
            action: "search".into(),
            target: "web".into(),
            arguments: "{}".into(),
            connection_id: None,
            mark: None,
        },
        marks: BOTH,
        note: String::new(),
    })
}

/// A central workspace with something of everything, two cards and a draft on its way among it.
fn filled() -> Place {
    let place = Place::new();
    let vault = Arc::new(place.vault());
    let mut history = History::open(Arc::clone(&vault), NOW, 1).unwrap();
    let question = Said::User {
        text: "a question".into(),
        project: None,
        spoken: false,
        files: Vec::new(),
    };
    let file = ("b.txt".to_owned(), b"said words".to_vec());
    history.say_with("a", question, vec![file], NOW).unwrap();
    history.add(card(CardState::Open), NOW).unwrap();
    history.add(card(CardState::Taken), NOW).unwrap();
    history.mark(BOTH).unwrap();
    let mut memory = Memory::open(Arc::clone(&vault)).unwrap();
    assert!(memory.set_instructions("be brief", NOW).is_ok());
    let mut sources = Sources::open(Arc::clone(&vault)).unwrap();
    sources
        .change(|chosen| {
            chosen.operator = Some(Operator::default());
            chosen.connections = VisibleConnections::All {
                except: vec!["private".into()],
            };
            chosen.folders = vec!["/private".into()];
            chosen.days = 30;
        })
        .unwrap();
    let mut drafts = Drafts::open(Arc::clone(&vault)).unwrap();
    for id in ["waits", "goes"] {
        drafts.add(draft(id), Names::default(), "mark".into()).unwrap();
    }
    let hand = crate::drafts::Hand::Agent { marks: BOTH };
    drafts
        .attach("waits", hand, ("a.txt", b"attached words".to_vec()), NOW)
        .unwrap();
    drafts.take("goes", 1, NOW).unwrap();
    let plans = json!({"paused": false, "automations": [
        {"automation": {"id": "r", "work": {"kind": "reminder", "text": "call"}}, "due": 5, "agreed": "x"},
        {"automation": {"id": "s", "work": {"kind": "script", "text": "rm"}}, "due": 5},
    ]});
    vault.write("plans", &plans).unwrap();
    vault.write_bytes("draft-gone-left", b"left over".to_vec()).unwrap();
    place
}

fn bring(load: &Load, arrived: &mut Arrived) {
    let mut at = usize::try_from(arrived.sum().files).unwrap();
    while let Some((name, content)) = load.file(at).unwrap() {
        let is = hash(&content);
        arrived.add(&name, content, &is).unwrap();
        at += 1;
    }
}

#[test]
fn all_of_it_arrives_and_nothing_open_or_allowed_with_it() {
    let (from, to) = (filled(), Place::new());
    let vault = from.vault();
    assert!(check(&vault).unwrap() > 0);
    let load = Load::of(&vault, &settings(), || true).unwrap();
    let mut arrived = Arrived::open(to.vault(), true).unwrap();
    bring(&load, &mut arrived);
    assert!(arrived.is_whole(&load.sum).unwrap());

    let vault = Arc::new(to.vault());
    assert_eq!(super::settings(&vault).unwrap(), Some(settings()));
    settled(&vault).unwrap();
    assert_eq!(super::settings(&vault).unwrap(), None);
    let history = History::open(Arc::clone(&vault), NOW, 1).unwrap();
    let states = |entries: &[TalkEntry]| -> Vec<CardState> {
        let cards = entries.iter().filter_map(|entry| match &entry.said {
            Said::Card(card) => Some(card.state),
            _ => None,
        });
        cards.collect()
    };
    assert_eq!(states(history.entries()), [CardState::Discarded, CardState::Unclear]);
    assert_eq!((history.marks(), history.follows().len()), (BOTH, 0));
    let said = history.last_input().unwrap().files.remove(0);
    let (_, content) = history.file(said.entry, &said.file.id).unwrap().unwrap();
    assert_eq!(content, b"said words");
    let memory = Memory::open(Arc::clone(&vault)).unwrap();
    assert_eq!(memory.instructions(), "be brief");
    let sources = Sources::open(Arc::clone(&vault)).unwrap();
    let chosen = sources.chosen();
    assert!(chosen.operator.is_none() && chosen.folders.is_empty() && !chosen.connections.holds("k"));
    assert_eq!(chosen.days, 30);
    let mut drafts = Drafts::open(Arc::clone(&vault)).unwrap();
    assert_eq!(drafts.get("waits").unwrap().marks, BOTH);
    let file = drafts.get("waits").unwrap().attachments.first().unwrap().id.clone();
    assert_eq!(drafts.file("waits", &file).unwrap().1, b"attached words");
    assert_eq!(drafts.get("goes").unwrap().state, DraftState::Unclear);
    assert!(drafts.take("goes", 1, NOW).is_err(), "never sent again");
    let plans: Value = vault.read("plans").unwrap().unwrap();
    assert_eq!(plans["automations"].as_array().unwrap().len(), 1);
    assert!(!plans.to_string().contains("agreed"));
    assert!(vault.read_bytes("draft-gone-left").unwrap().is_none());
    for file in std::fs::read_dir(to.folder.path()).unwrap() {
        let bytes = std::fs::read(file.unwrap().path()).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("words"), "nothing lies open");
    }
}

#[test]
fn it_goes_on_after_the_file_that_came_last() {
    let (from, to) = (filled(), Place::new());
    let vault = from.vault();
    let load = Load::of(&vault, &settings(), || true).unwrap();
    for at in 0..usize::try_from(load.sum.files).unwrap() {
        let mut arrived = Arrived::open(to.vault(), false).unwrap();
        assert_eq!(arrived.sum().files, u64::try_from(at).unwrap());
        assert!(!arrived.is_whole(&load.sum).unwrap());
        let (name, content) = load.file(at).unwrap().unwrap();
        let torn = arrived.add(&name, content.get(1..).unwrap().to_vec(), &hash(&content));
        assert!(matches!(torn, Err(Refused::Other)));
        let is = hash(&content);
        arrived.add(&name, content, &is).unwrap();
    }
    assert!(Arrived::open(to.vault(), false).unwrap().is_whole(&load.sum).unwrap());
    let anew = Arrived::open(to.vault(), true).unwrap();
    assert_eq!((anew.sum().files, to.vault().names().unwrap().len()), (0, 0));
}

#[test]
fn only_known_files_go_and_come() {
    let (from, to) = (filled(), Place::new());
    let vault = from.vault();
    let mut arrived = Arrived::open(to.vault(), true).unwrap();
    for name in [
        "../right",
        "talk-1",
        "notes",
        "arrival",
        "draft-a/b-c",
        "draft-x",
        "said-1-a",
    ] {
        let content = b"{}".to_vec();
        let is = hash(&content);
        assert!(
            matches!(arrived.add(name, content, &is), Err(Refused::Strange)),
            "{name}"
        );
    }
    vault.write("notes", &1).unwrap();
    assert!(matches!(check(&vault), Err(Refused::Strange)));
}

#[test]
fn a_frozen_vault_changes_no_more() {
    let place = filled();
    let vault = place.vault();
    vault.freeze();
    assert!(vault.write("memory", &1).is_err() && vault.remove("memory").is_err());
    assert!(vault.read_bytes("memory").unwrap().is_some());
    assert!(place.vault().write("memory", &1).is_ok(), "until it is opened again");
}
