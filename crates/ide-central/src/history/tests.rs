use super::*;
use crate::seal::new_key;
use crate::wire::{Card, CardAsk};

const DAY: u64 = 24 * 60 * 60;
/// Noon in most time zones, so that no test runs across the hour the night begins at.
const NOON: u64 = 20_000 * DAY + DAY / 2;
const PRIVATE: Marks = Marks {
    private: true,
    foreign: false,
};

fn vault(folder: &ide_core::testing::Scratch, key: &str) -> Arc<Vault> {
    Arc::new(Vault::open(folder.path().to_owned(), key).unwrap())
}

fn agent(text: &str, writes: bool) -> Said {
    Said::Agent {
        text: text.into(),
        agent: "Own".into(),
        writes,
    }
}

fn card() -> Said {
    Said::Card(Card {
        state: CardState::Open,
        revision: 1,
        ask: CardAsk::Search {
            connection: "Web".into(),
            action: "search".into(),
            target: "web".into(),
            arguments: "{}".into(),
            connection_id: None,
            mark: None,
        },
        marks: Marks::default(),
        note: String::new(),
    })
}

fn say(history: &mut History, once: &str, text: &str, now: u64) -> Option<u64> {
    let said = Said::User {
        text: text.into(),
        project: None,
        spoken: false,
        files: Vec::new(),
    };
    history.say(once, said, now).unwrap()
}

fn texts(entries: &Entries) -> Vec<String> {
    entries.entries.iter().map(|entry| words(&entry.said)).collect()
}

#[test]
fn the_conversation_stays_one_over_new_beginnings_and_restarts() {
    let folder = ide_core::testing::scratch("central-history");
    let key = new_key().unwrap();
    let mut history = History::open(vault(&folder, &key), NOON, 10).unwrap();
    assert!(say(&mut history, "a", "first question", NOON).is_some());
    assert!(say(&mut history, "a", "first question", NOON).is_none(), "said once");
    assert!(history.is_unanswered());
    history.add(agent("first answer", false), NOON).unwrap();
    assert!(!history.is_unanswered() && !history.is_due(NOON + 60));
    let waits = history.add(card(), NOON).unwrap();
    history.mark(PRIVATE).unwrap();

    assert!(history.is_due(NOON + DAY) && !history.is_overdue(NOON + DAY));
    assert!(history.is_overdue(NOON + 4 * DAY));
    history
        .begin(("They asked once.".into(), Marks::default()), u64::MAX, NOON + DAY)
        .unwrap();
    assert_eq!(history.marks(), PRIVATE, "the summary holds what stood there");
    assert_eq!(
        history.last_input(),
        None,
        "what was said before is no last input any more"
    );
    assert_eq!(history.follows(), [waits]);
    assert!(!history.is_due(NOON + 3 * DAY), "nothing was said since");
    say(&mut history, "b", "second question", NOON + DAY);

    let history = History::open(vault(&folder, &key), NOON + DAY, 1000).unwrap();
    let all = history.before(u64::MAX, PAGE).unwrap();
    assert_eq!(texts(&all)[..2], ["first question", "first answer"]);
    assert_eq!(texts(&all).last().unwrap(), "second question");
    let last = history.before(u64::MAX, 2).unwrap();
    assert!(last.earlier && last.entries.len() == 2);
    let (found, marks) = history.search("FIRST").unwrap();
    assert_eq!(texts(&found), ["first answer", "first question"]);
    assert_eq!(marks, PRIVATE);
}

#[test]
fn a_client_hears_only_of_what_changed_also_in_earlier_parts() {
    let folder = ide_core::testing::scratch("central-since");
    let mut history = History::open(vault(&folder, &new_key().unwrap()), NOON, 10).unwrap();
    let waits = history.add(card(), NOON).unwrap();
    history
        .begin((String::new(), Marks::default()), u64::MAX, NOON)
        .unwrap();
    let known = history.revision();
    say(&mut history, "a", "hello", NOON);
    let discard = |said: &mut Said| {
        if let Said::Card(card) = said {
            card.state = CardState::Discarded;
        }
    };
    assert!(history.change(waits, discard).unwrap() && !history.change(waits, discard).unwrap());
    let (news, whole) = history.since(Some(known)).unwrap();
    let ids: Vec<u64> = news.entries.iter().map(|entry| entry.id).collect();
    assert!(!whole && ids.len() == 2 && ids[0] == waits, "{news:?}");
    for unknown in [None, Some(3), Some(history.revision() + 9)] {
        assert!(history.since(unknown).unwrap().1, "{unknown:?}");
    }
}

#[test]
fn what_the_servers_end_left_half_done_is_told_and_not_repeated() {
    let folder = ide_core::testing::scratch("central-half");
    let key = new_key().unwrap();
    let mut history = History::open(vault(&folder, &key), NOON, 10).unwrap();
    let taken = history.add(card(), NOON).unwrap();
    let take = |said: &mut Said| {
        if let Said::Card(card) = said {
            card.state = CardState::Taken;
        }
    };
    history.change(taken, take).unwrap();
    history
        .begin((String::new(), Marks::default()), u64::MAX, NOON)
        .unwrap();
    let half = history.add(agent("Let me", true), NOON).unwrap();
    history.show(half, "Let me see");
    let history = History::open(vault(&folder, &key), NOON, 100).unwrap();
    let state = history.get(taken).unwrap().unwrap().said;
    assert!(matches!(state, Said::Card(card) if card.state == CardState::Unclear));
    assert_eq!(history.get(half).unwrap().unwrap().said, agent("Let me", false));
}

#[test]
fn it_is_deleted_whole_and_by_age() {
    let folder = ide_core::testing::scratch("central-clear");
    let key = new_key().unwrap();
    let mut history = History::open(vault(&folder, &key), NOON, 10).unwrap();
    say(&mut history, "a", "old secret", NOON);
    history
        .begin((String::new(), Marks::default()), u64::MAX, NOON + DAY)
        .unwrap();
    say(&mut history, "b", "new", NOON + DAY);
    history
        .begin((String::new(), Marks::default()), u64::MAX, NOON + 2 * DAY)
        .unwrap();
    history.prune(2, NOON + 2 * DAY).unwrap();
    assert_eq!(history.parts.len(), 3);
    history.prune(1, NOON + 2 * DAY).unwrap();
    assert!(history.search("secret").unwrap().0.entries.is_empty());
    let (first, next) = history.export(0).unwrap();
    assert!(first.unwrap().text.contains("new") && next.is_some());

    let known = history.revision();
    history.clear(NOON + 2 * DAY).unwrap();
    assert!(history.since(Some(known)).unwrap().1, "a client drops what it has");
    assert_eq!(history.before(u64::MAX, PAGE).unwrap(), Entries::default());
    assert_eq!(vault(&folder, &key).names().unwrap().len(), 1);
    assert_eq!(history.last_input(), None);
}

#[test]
fn what_was_said_meanwhile_is_answered_after_a_new_beginning() {
    let folder = ide_core::testing::scratch("central-history-carried");
    let mut history = History::open(vault(&folder, &new_key().unwrap()), NOON, 1).unwrap();
    let heard = say(&mut history, "a", "first", NOON).unwrap();
    let meanwhile = say(&mut history, "b", "second", NOON).unwrap();
    history.add(agent("on the first", false), NOON).unwrap();
    history.mark(PRIVATE).unwrap();
    let begun = NOON + 4 * DAY;
    assert!(history.is_overdue(begun));
    history.begin((String::new(), Marks::default()), heard, begun).unwrap();
    assert!(history.is_unanswered());
    assert_eq!(history.last_asked(), Some(meanwhile));
    assert_eq!(history.last_input().map(|input| input.text), Some("second".into()));
    assert_eq!(history.marks(), PRIVATE, "it was said with that in mind");
    history.add(agent("on the second", false), begun).unwrap();
    assert!(!history.is_unanswered());
}

#[test]
fn what_the_user_or_a_search_brings_after_the_last_answer_still_waits() {
    let folder = ide_core::testing::scratch("central-history-answered");
    let mut history = History::open(vault(&folder, &new_key().unwrap()), NOON, 1).unwrap();
    assert_eq!(history.answered(), 0);
    say(&mut history, "a", "first", NOON);
    let answer = history.add(agent("on the first", false), NOON).unwrap();
    let found = Said::Found {
        card: 1,
        connection: "Web".into(),
        text: "a hit".into(),
    };
    let found = history.add(found, NOON).unwrap();
    assert_eq!(history.answered(), answer);
    let answered = history.answered();
    history
        .begin((String::new(), Marks::default()), answered, NOON + DAY)
        .unwrap();
    assert!(history.is_unanswered());
    assert_eq!(history.last_asked(), Some(found));
}

#[test]
fn a_message_is_known_again_after_many_others_and_a_new_beginning() {
    let folder = ide_core::testing::scratch("central-history-known");
    let key = new_key().unwrap();
    let mut history = History::open(vault(&folder, &key), NOON, 1).unwrap();
    assert!(say(&mut history, "lost", "do it", NOON).is_some());
    for number in 0..250 {
        assert!(say(&mut history, &format!("mac-{number}"), "more", NOON).is_some());
    }
    assert!(say(&mut history, "lost", "do it", NOON).is_none());
    history
        .begin((String::new(), Marks::default()), u64::MAX, NOON + DAY)
        .unwrap();
    let mut history = History::open(vault(&folder, &key), NOON + 90 * DAY, 1000).unwrap();
    assert!(say(&mut history, "lost", "do it", NOON + 90 * DAY).is_none());
    history.clear(NOON + 90 * DAY).unwrap();
    assert!(say(&mut history, "lost", "do it", NOON + 90 * DAY).is_none());

    say(&mut history, "later", "much later", NOON + 400 * DAY);
    assert_eq!(history.now.known.len(), 1, "a year is enough");
}

#[test]
fn the_calls_an_earlier_version_kept_are_still_known() {
    let folder = ide_core::testing::scratch("central-history-once");
    let vault = vault(&folder, &new_key().unwrap());
    let mut part = serde_json::to_value(Part {
        number: 1,
        began: NOON,
        once: vec!["a".into()],
        ..Part::default()
    })
    .unwrap();
    part.as_object_mut().unwrap().remove("known");
    vault.write(&name(1), &part).unwrap();
    let mut history = History::open(vault, NOON, 1).unwrap();
    assert!(say(&mut history, "a", "again", NOON).is_none());
    assert!(say(&mut history, "b", "new", NOON).is_some());
}

/// A conversation of three parts, each with a message.
fn three_parts(vault: Arc<Vault>) -> History {
    let mut history = History::open(vault, NOON, 1).unwrap();
    for number in 1..=3 {
        say(&mut history, &number.to_string(), &format!("message {number}"), NOON);
        if number < 3 {
            history
                .begin((String::new(), Marks::default()), u64::MAX, NOON)
                .unwrap();
        }
    }
    history
}

#[test]
fn a_deletion_that_cannot_begin_leaves_the_conversation_as_it_is() {
    let folder = ide_core::testing::scratch("central-clear-unwritten");
    let vault = vault(&folder, &new_key().unwrap());
    let mut history = three_parts(Arc::clone(&vault));
    let before = (history.before(u64::MAX, PAGE).unwrap(), history.revision());
    // Nothing can be written any more, as on a full disk.
    vault.freeze();
    assert!(history.clear(NOON).is_err());
    assert_eq!((history.before(u64::MAX, PAGE).unwrap(), history.revision()), before);
    assert_eq!(history.search("message").unwrap().0.entries.len(), 3);
}

#[test]
fn what_could_not_be_deleted_stays_known_and_goes_with_the_next_attempt() {
    let folder = ide_core::testing::scratch("central-clear-unremoved");
    let key = new_key().unwrap();
    let mut history = three_parts(vault(&folder, &key));
    // A folder in the place of the first part cannot be removed as a file.
    let first = folder.path().join("talk-00000001.sealed");
    let aside = folder.path().join("aside");
    std::fs::rename(&first, &aside).unwrap();
    std::fs::create_dir(&first).unwrap();
    assert!(history.clear(NOON).is_err());
    std::fs::remove_dir(&first).unwrap();
    std::fs::rename(&aside, &first).unwrap();

    let left = history.search("message").unwrap().0;
    assert_eq!(texts(&left), ["message 1"], "the others are gone, and it still shows");
    assert_eq!(vault(&folder, &key).names().unwrap().len(), 2);
    history.clear(NOON).unwrap();
    assert_eq!(vault(&folder, &key).names().unwrap().len(), 1);
    let again = History::open(vault(&folder, &key), NOON, 1000).unwrap();
    assert_eq!(again.before(u64::MAX, PAGE).unwrap(), Entries::default());
}

#[test]
fn what_the_user_attached_lies_sealed_beside_its_part_and_goes_with_it() {
    let folder = ide_core::testing::scratch("central-said-files");
    let key = new_key().unwrap();
    let mut history = History::open(vault(&folder, &key), NOON, 10).unwrap();
    let said = |text: &str| Said::User {
        text: text.into(),
        project: None,
        spoken: false,
        files: Vec::new(),
    };
    let notes = || vec![("notes.txt".to_owned(), b"harbour plans".to_vec())];
    let sealed = || {
        let names = std::fs::read_dir(folder.path()).unwrap();
        let names = names.map(|file| file.unwrap().file_name().into_string().unwrap());
        names.filter(|name| name.starts_with(ATTACHED)).count()
    };
    let first = history.say_with("a", said(""), notes(), NOON).unwrap().unwrap();
    assert!(history.say_with("a", said(""), notes(), NOON).unwrap().is_none());
    assert_eq!(sealed(), 1, "a repeated call leaves no second copy");
    let input = history.last_input().unwrap();
    let [WorkFile { entry, file }] = input.files.as_slice() else {
        panic!("one file: {input:?}");
    };
    assert_eq!((*entry, file.name.as_str(), file.size), (first, "notes.txt", 13));
    assert_eq!(of_handle(&handle(first, &file.id)), Some((first, file.id.as_str())));
    assert_eq!(history.search("NOTES").unwrap().0.entries.len(), 1, "found by its name");
    assert!(history.file(first, "another").unwrap().is_none());
    assert!(history.file(first + 1, &file.id).unwrap().is_none());

    history.begin((String::new(), Marks::default()), 0, NOON + DAY).unwrap();
    let mut history = History::open(vault(&folder, &key), NOON + DAY, 1000).unwrap();
    assert_eq!(
        history.last_input().unwrap().files,
        input.files,
        "it still waits for its answer"
    );
    let (_, content) = history.file(first, &file.id).unwrap().unwrap();
    assert_eq!(content, b"harbour plans");
    for file in std::fs::read_dir(folder.path()).unwrap() {
        let bytes = std::fs::read(file.unwrap().path()).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("harbour"), "it lies open");
    }

    history
        .say_with("b", said("two"), [notes(), notes()].concat(), NOON + DAY)
        .unwrap();
    assert_eq!(sealed(), 3);
    history.prune(30, NOON + 40 * DAY).unwrap();
    assert_eq!(sealed(), 2, "those of the part that is too old went with it");
    assert!(history.file(first, &file.id).unwrap().is_none());
    history.clear(NOON + 40 * DAY).unwrap();
    assert_eq!(sealed(), 0);
}

#[test]
fn a_message_that_is_not_kept_leaves_no_file() {
    let folder = ide_core::testing::scratch("central-said-frozen");
    let vault = vault(&folder, &new_key().unwrap());
    let mut history = History::open(Arc::clone(&vault), NOON, 10).unwrap();
    vault.freeze();
    let said = Said::User {
        text: "look".into(),
        project: None,
        spoken: false,
        files: Vec::new(),
    };
    let file = ("a.txt".to_owned(), b"a".to_vec());
    assert!(history.say_with("a", said, vec![file], NOON).is_err());
    assert!(vault.names().unwrap().is_empty() && history.entries().is_empty());
}

#[test]
fn only_the_name_of_an_attached_file_counts_as_one() {
    assert!(is_attached("said-00000001-0a1b"));
    for wrong in [
        "said-1-0a1b",
        "said-00000001-",
        "said-00000001-a-b",
        "said-00000001-../x",
        "talk-00000001",
    ] {
        assert!(!is_attached(wrong), "{wrong}");
    }
    assert_eq!(of_handle("7"), None);
    assert_eq!(of_handle("x-7"), None);
}

#[test]
fn an_export_names_the_files_of_a_message() {
    let said = Said::User {
        text: "Look".into(),
        project: None,
        spoken: false,
        files: vec![DraftAttachment {
            id: "0a".into(),
            name: "plan.pdf".into(),
            size: 12,
        }],
    };
    let entry = TalkEntry {
        id: 1,
        at: 0,
        revision: 0,
        said,
    };
    assert_eq!(markdown(&[entry]), "**›** Look\n\n*plan.pdf*\n");
}
