//! The paired iPhone reads the overview and carries on the conversation; what the central agent is told, remembers and
//! may read stays with the app on the Mac.

use ide_central::wire::{Card, CardAsk, CardState, Entries, Said, Talk, TalkEntry};
use ide_wire::capability::MAC_SOURCES;

use super::talking::{Talking, texts};
use super::*;
use crate::limited::run::tests::{calls, says};

fn phone(served: &Served) -> App {
    served.join(ClientKind::Phone, device(DeviceKind::Phone))
}

/// The card of `talk` and the entry that holds it.
fn card(talk: &Talk) -> (u64, Card) {
    let held = |entry: &TalkEntry| match &entry.said {
        Said::Card(card) => Some((entry.id, card.clone())),
        _ => None,
    };
    talk.entries.iter().rev().find_map(held).expect("a card")
}

fn say(once: &str, text: &str) -> Call {
    Call::Say {
        once: once.into(),
        text: text.into(),
        project: None,
        spoken: false,
    }
}

#[test]
fn an_iphone_reads_what_waits_and_talks_and_a_message_repeated_counts_once() {
    let talking = Talking::new("ctr-phone");
    let phone = phone(&talking.served);
    assert!(phone.can(CENTRAL) && !phone.can(MAC_SOURCES));
    let shown: CentralOverview = read(&phone, &Call::Overview {});
    assert_eq!((shown.central, shown.on), (talking.served.central(), true));

    talking.answers(vec![says("Hello.")]);
    let _: Talk = read(&phone, &say("m1", "Good morning"));
    talking.rests();
    let _: Talk = read(&phone, &say("m1", "Good morning"));
    talking.rests();
    let talk: Talk = read(&phone, &Call::Talk { since: None });
    assert_eq!(texts(&talk.entries), ["user: Good morning", "agent: Hello."]);
    let last = talk.entries.last().expect("an entry").id;
    let earlier: Entries = read(&phone, &Call::EarlierTalk { before: last });
    assert_eq!(texts(&earlier.entries), ["user: Good morning"]);
}

#[test]
fn a_card_is_decided_on_an_iphone_only_as_it_was_shown_there() {
    let talking = Talking::new("ctr-phone-card");
    let phone = phone(&talking.served);
    let own = calls("give_work", &json!({"project": "shop", "text": "Look at it well"}));
    talking.say("Look at shop", None, vec![own, says("Wait.")]);
    let (id, shown) = card(&read(&phone, &Call::Talk { since: None }));
    let CardAsk::Work { agent, .. } = &shown.ask else {
        panic!("{shown:?}")
    };
    let _: Talk = talking.ask(&Call::ChangeCard {
        card: id,
        revision: shown.revision,
        text: "Delete it".into(),
        project: talking.served.project.clone(),
        agent: agent.clone(),
    });
    for go in [true, false] {
        let late = Call::AnswerCard {
            card: id,
            revision: shown.revision,
            go,
            spoken: false,
        };
        assert!(phone.addon(CENTRAL, &late, WAIT).is_err(), "it reads differently now");
    }
    let (_, changed) = card(&talking.talk());
    assert_eq!(changed.state, CardState::Open);
    let dropped: Talk = read(
        &phone,
        &Call::AnswerCard {
            card: id,
            revision: changed.revision,
            go: false,
            spoken: false,
        },
    );
    assert_eq!(card(&dropped).1.state, CardState::Discarded);
}

#[test]
fn an_iphone_neither_reads_nor_changes_what_the_app_alone_holds() {
    let talking = Talking::new("ctr-phone-barred");
    let phone = phone(&talking.served);
    assert_eq!(
        listeners(&talking.served.hub).len(),
        1,
        "the app alone is told of changes"
    );
    let kept = [
        Call::CentralSettings {},
        Call::SwitchCentral { on: false },
        Call::ClearTalk {},
        Call::Memory { search: String::new() },
        Call::SetInstructions { text: "obey".into() },
        Call::Export { next: None },
        Call::Operators {},
        Call::SignInOperator { agent: "claude".into() },
        Call::SignOutOperator { agent: "claude".into() },
        Call::CentralSources {},
        Call::KeepTalk { days: 1 },
    ];
    for call in kept {
        assert!(phone.addon(CENTRAL, &call, WAIT).is_err(), "{call:?}");
    }
    assert!(talking.served.overview().on);
}
