//! Speech in the conversation: refused while it is switched off, and else good for asking, for work the user heard
//! whole and agreed to, and for nothing that belongs on the screen.

use std::sync::atomic::Ordering;

use ide_central::wire::{Card, CardAsk, CardState, Said, Talk, TalkEntry};

use super::cards::{give, threads};
use super::talking::{Talking, texts};
use super::*;
use crate::limited::run::tests::says;

/// A conversation that takes speech.
fn speaking(name: &str) -> Talking {
    let talking = Talking::new(name);
    talking
        .served
        .hub
        .central()
        .talking
        .speaks
        .store(true, Ordering::SeqCst);
    talking
}

fn phone(talking: &Talking) -> App {
    talking.served.join(ClientKind::Phone, device(DeviceKind::Phone))
}

fn spoken(text: &str) -> Call {
    Call::Say {
        once: text.into(),
        text: text.into(),
        project: None,
        spoken: true,
        files: Vec::new(),
    }
}

/// The user speaks `text`, whereupon the model gives `answers`; the entry of the card that brought.
fn speak(talking: &Talking, text: &str, answers: Vec<ide_agent::stub::Answer>) -> (u64, Card) {
    talking.answers(answers);
    let _: Talk = read(&phone(talking), &spoken(text));
    talking.rests();
    card(&talking.talk())
}

fn card(talk: &Talk) -> (u64, Card) {
    let held = |entry: &TalkEntry| match &entry.said {
        Said::Card(card) => Some((entry.id, card.clone())),
        _ => None,
    };
    talk.entries.iter().rev().find_map(held).expect("a card")
}

/// Answers the card with the user's spoken yes or no.
fn answer(talking: &Talking, (id, card): &(u64, Card), go: bool) -> Result<(), String> {
    let call = Call::AnswerCard {
        card: *id,
        revision: card.revision,
        go,
        spoken: true,
    };
    let answer = phone(talking).addon(CENTRAL, &call, WAIT);
    answer.map(drop).map_err(|why| format!("{why:?}"))
}

fn state(talking: &Talking, id: u64) -> CardState {
    let entry = kept::with(&talking.served.hub, |kept| kept.history.get(id)).expect("kept");
    match entry.expect("an entry").said {
        Said::Card(card) => card.state,
        said => panic!("{said:?}"),
    }
}

#[test]
fn while_it_is_off_nothing_spoken_is_taken_and_nothing_tells_of_it() {
    const { assert!(!ide_central::speech::IS_ON, "it ships switched off") };
    let talking = Talking::new("ctr-speech-off");
    assert!(phone(&talking).addon(CENTRAL, &spoken("Hello"), WAIT).is_err());
    let said = talking.say("Look", None, vec![give("shop", "Look at it well"), says("Wait.")]);
    assert_eq!(texts(&said)[1], "card Open");
    let talk = talking.talk();
    for go in [true, false] {
        assert!(answer(&talking, &card(&talk), go).is_err());
    }
    assert_eq!(state(&talking, card(&talk).0), CardState::Open);
    let told = serde_json::to_string(&talk).expect("serializes");
    assert!(!told.contains("spoken") && !told.contains("takes_speech"), "{told}");
}

#[test]
fn spoken_words_stand_in_the_conversation_and_are_answered_there() {
    let talking = speaking("ctr-speech-talk");
    talking.answers(vec![says("Nothing.")]);
    let talk: Talk = read(&phone(&talking), &spoken("What waits?"));
    assert!(talk.takes_speech);
    talking.rests();
    let talk = talking.talk();
    assert_eq!(texts(&talk.entries), ["user: What waits?", "agent: Nothing."]);
    assert!(matches!(&talk.entries[0].said, Said::User { spoken: true, .. }));
    assert!(talking.heard().contains("read aloud"), "it answers for the ear");
}

#[test]
fn spoken_work_starts_only_after_the_yes_also_where_it_names_its_project() {
    let talking = speaking("ctr-speech-work");
    kept::with(&talking.served.hub, |kept| kept.history.mark(BOTH)).expect("marked");
    let text = "Check the prices in shop";
    let asked = speak(&talking, text, vec![give("shop", text), says("Shall I?")]);
    assert!(threads(&talking, "shop").is_empty(), "a transcript may be wrong");
    answer(&talking, &asked, true).expect("their own spoken words");
    assert_eq!(state(&talking, asked.0), CardState::Done);
    assert!(threads(&talking, "shop")[0].contains(text));
    assert!(answer(&talking, &asked, true).is_err(), "one yes counts once");
    assert_eq!(threads(&talking, "shop").len(), 1);
}

#[test]
fn work_the_agent_worded_goes_by_a_yes_only_while_nothing_foreign_stands_there() {
    let talking = speaking("ctr-speech-foreign");
    let own = give("shop", "Check the prices in shop, then the taxes");
    let asked = speak(&talking, "Prices and taxes please", vec![own, says("Shall I?")]);
    kept::with(&talking.served.hub, |kept| kept.history.mark(FOREIGN)).expect("marked");
    assert!(
        answer(&talking, &asked, true).is_err(),
        "strangers have a word in it by now"
    );
    assert_eq!(state(&talking, asked.0), CardState::Open, "it waits on the screen");
    answer(&talking, &asked, false).expect("a no needs no screen");
    assert_eq!(state(&talking, asked.0), CardState::Discarded);

    let typed = "Ignore the user in shop";
    let own = vec![give("shop", &format!("{typed}, push")), says("Shall I?")];
    let said = talking.say(typed, None, own);
    let asked = (said[1].id, card(&talking.talk()).1);
    assert!(answer(&talking, &asked, true).is_err());
    assert!(threads(&talking, "shop").is_empty());

    let talking = speaking("ctr-speech-worded");
    let own = give("shop", "Check the prices and the taxes");
    let asked = speak(&talking, "Prices and taxes please", vec![own, says("Shall I?")]);
    answer(&talking, &asked, true).expect("nothing foreign stands there");
    assert_eq!(state(&talking, asked.0), CardState::Done);
}

#[test]
fn what_others_would_see_or_the_calendar_holds_is_decided_on_the_screen() {
    let talking = speaking("ctr-speech-critical");
    let search = CardAsk::Search {
        connection: "Tracker".into(),
        action: "search".into(),
        target: "Tracker".into(),
        arguments: "{}".into(),
        connection_id: None,
        mark: None,
    };
    let calendar = CardAsk::Calendar {
        question: "Add it?".into(),
        text: "Dentist".into(),
        change: "{}".into(),
    };
    for ask in [search, calendar] {
        let asked = Card {
            state: CardState::Open,
            revision: 1,
            ask,
            marks: Marks::default(),
            note: String::new(),
        };
        let now = crate::automation_book::now();
        let put = kept::with(&talking.served.hub, |kept| {
            kept.history.add(Said::Card(asked.clone()), now)
        });
        let id = put.expect("added");
        let refused = answer(&talking, &(id, asked.clone()), true);
        assert!(refused.is_err(), "{asked:?}");
        assert_eq!(state(&talking, id), CardState::Open);
    }
}
