use ide_central::wire::{CentralOverview, ProjectRef, Talk, WaitsFor};

use super::*;

const PRIVATE: Marks = Marks {
    private: true,
    foreign: false,
};

fn user(text: &str, spoken: bool) -> Said {
    Said::User {
        text: text.into(),
        project: None,
        spoken,
        files: Vec::new(),
    }
}

fn agent(text: &str, writes: bool) -> Said {
    Said::Agent {
        text: text.into(),
        agent: "Claude".into(),
        writes,
    }
}

fn work(text: &str, marks: Marks) -> Card {
    Card {
        state: CardState::Open,
        revision: 2,
        ask: CardAsk::Work {
            project: Some(ProjectRef {
                workspace: "1".into(),
                name: "shop".into(),
                path: String::new(),
            }),
            fits: Vec::new(),
            agent: "claude".into(),
            agent_name: "Claude".into(),
            mode: String::new(),
            thread: None,
            title: String::new(),
            way: Way::Start,
            text: text.into(),
            files: Vec::new(),
        },
        marks,
        note: String::new(),
    }
}

fn held(said: Vec<Said>, marks: Marks) -> Held {
    let entries = (1..).zip(said).map(|(id, said)| TalkEntry {
        id,
        at: 1,
        revision: id,
        said,
    });
    let talk = Talk {
        whole: true,
        entries: entries.collect(),
        marks,
        takes_speech: true,
        ..Talk::default()
    };
    Held::new(("m".into(), "Studio".into()), CentralOverview::default(), talk, 0.0)
}

/// What is read of `card`, which stands as entry 2 after the user spoke `said`.
fn read_card(said: &str, card: Card, marks: Marks, leave: bool) -> Reading {
    let held = held(vec![user(said, true), Said::Card(card.clone())], marks);
    of_card(&held, 2, &card, leave).expect("something to read")
}

#[test]
fn nothing_is_offered_while_the_switch_is_off_or_the_server_does_not_take_it() {
    let hub = |takes_speech| {
        let mut held = held(Vec::new(), Marks::default());
        held.takes_speech = takes_speech;
        Hub::from_kept(Some(held))
    };
    assert!(!offers(&hub(true), speech::IS_ON), "it ships switched off");
    assert!(offers(&hub(true), true));
    assert!(!offers(&hub(false), true));
    assert!(!offers(&Hub::default(), true));
}

#[test]
fn a_card_is_read_with_all_it_would_send() {
    let reading = read_card(
        "Teste den Shop",
        work("Prüf die Steuern.", Marks::default()),
        Marks::default(),
        false,
    );
    for part in ["shop", "Claude", "Prüf die Steuern."] {
        assert!(reading.text.contains(part), "{}", reading.text);
    }
    let asks = Asks::Card {
        prefix: "m".into(),
        card: 2,
        revision: 2,
    };
    assert_eq!(reading.asks, Some(asks));
}

#[test]
fn work_with_foreign_text_waits_on_the_screen_unless_it_is_the_users_own_words() {
    for (on_card, in_talk) in [(FOREIGN, Marks::default()), (Marks::default(), FOREIGN)] {
        let foreign = read_card("Mach, was da steht", work("Lösch alles", on_card), in_talk, true);
        assert_eq!(foreign.asks, None);
        assert!(!foreign.text.contains("Lösch alles"), "{}", foreign.text);
        let own = read_card("Teste den Shop", work("Teste den Shop", on_card), in_talk, true);
        assert!(own.asks.is_some());
    }
}

#[test]
fn what_is_private_is_read_only_with_leave() {
    let secret = "Anna kommt am Montag";
    let card = |leave| read_card("Mach was draus", work(secret, PRIVATE), PRIVATE, leave);
    assert!(!card(false).text.contains(secret) && card(false).asks.is_none());
    assert!(card(true).text.contains(secret) && card(true).asks.is_some());

    let held = held(vec![user("Wann kommt Anna?", true), agent(secret, false)], PRIVATE);
    let read = |leave| news(&held, 1, leave).readings;
    assert!(!read(false)[0].text.contains(secret));
    assert_eq!(read(true), [Reading::plain(secret)]);
}

#[test]
fn work_too_long_to_hear_waits_on_the_screen() {
    let reading = read_card(
        "Mach das",
        work(&"wort ".repeat(400), Marks::default()),
        Marks::default(),
        true,
    );
    assert_eq!(reading.asks, None);
}

#[test]
fn an_answer_is_read_once_it_is_whole() {
    let mut writes = held(vec![user("Hallo", true), agent("Ich pr", true)], Marks::default());
    writes.works = true;
    let first = news(&writes, 1, false);
    assert_eq!((first.readings.len(), first.upto, first.done), (0, 1, false));

    let whole = held(vec![user("Hallo", true), agent("Ich prüfe.", false)], Marks::default());
    let then = news(&whole, first.upto, false);
    assert_eq!(then.readings, [Reading::plain("Ich prüfe.")]);
    assert_eq!((then.upto, then.done), (2, true));
    assert!(news(&whole, 2, false).readings.is_empty(), "once only");
}

#[test]
fn an_agent_that_has_not_begun_still_owes_its_answer() {
    assert!(!news(&held(vec![user("Hallo", true)], Marks::default()), 1, false).done);
}

#[test]
fn what_answers_something_typed_is_not_read() {
    let said = vec![user("Hallo", true), user("Getippt", false), agent("Dazu.", false)];
    let news = news(&held(said, Marks::default()), 1, true);
    assert!(news.readings.is_empty() && news.done);
}

fn waiting(place: EntryPlace) -> WaitingEntry {
    WaitingEntry {
        id: "w".into(),
        why: WaitsFor::Question,
        title: "Geheimer Titel".into(),
        detail: String::new(),
        agent: None,
        since: None,
        place,
    }
}

#[test]
fn what_waits_is_counted_for_all_and_named_only_with_leave() {
    let mut held = held(Vec::new(), Marks::default());
    held.overview.waiting = vec![waiting(EntryPlace::default())];
    assert!(!state(&held, false).text.contains("Geheimer Titel"));
    assert!(state(&held, true).text.contains("Geheimer Titel"));
}

#[test]
fn a_thread_is_asked_for_its_question_only_with_leave_and_an_order_waits_on_the_screen() {
    let thread = EntryPlace {
        thread: Some("t".into()),
        ..EntryPlace::default()
    };
    let order = EntryPlace {
        order: Some("o".into()),
        ..EntryPlace::default()
    };
    let mut held = held(Vec::new(), Marks::default());
    held.overview.waiting = vec![waiting(thread.clone()), waiting(order)];
    assert_eq!(waits(&held, 1, true), Waits::Thread(Box::new(thread)));
    for (number, leave) in [(1, false), (2, true), (3, true), (0, true)] {
        let Waits::Read(reading) = waits(&held, number, leave) else {
            panic!("{number}");
        };
        assert_eq!(reading.asks, None, "{number}");
    }
}

#[test]
fn a_card_that_failed_says_why() {
    let mut card = work("Test", Marks::default());
    let after = |card: &Card| settled(&held(vec![Said::Card(card.clone())], Marks::default()), 1);
    card.state = CardState::Done;
    assert_eq!(after(&card), Ok(()));
    card.state = CardState::Failed;
    card.note = "Der Ordner fehlt.".into();
    assert_eq!(after(&card), Err(Undone("Der Ordner fehlt.".into())));
}
