//! The paired iPhone reads and changes what the app on the Mac does, but for what needs the Mac itself.

use ide_central::wire::{
    Card, CardAsk, CardState, CentralSettings, CentralSources, Drafts, Entries, Memory, Operators, Plans, QuietHours,
    Said, Talk, TalkEntry, Tasks, Versions, VisibleConnections, VisibleProjects,
};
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
        files: Vec::new(),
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
fn an_iphone_changes_the_settings_the_memory_and_the_reminders() {
    let talking = Talking::new("ctr-phone-settings");
    let phone = phone(&talking.served);
    let settings: CentralSettings = read(&phone, &Call::CentralSettings {});
    assert!(settings.on);
    let only = VisibleProjects::Only { projects: Vec::new() };
    let settings: CentralSettings = read(&phone, &Call::ChooseProjects { projects: only.clone() });
    assert_eq!(settings.visible, only);
    let hours = QuietHours {
        from: Moment::of(22, 0),
        to: Moment::of(7, 0),
    };
    let settings: CentralSettings = read(&phone, &Call::KeepQuiet { hours: Some(hours) });
    assert_eq!(settings.quiet, Some(hours));

    let all = VisibleConnections::All { except: Vec::new() };
    let sources: CentralSources = read(
        &phone,
        &Call::ChooseConnections {
            connections: all.clone(),
        },
    );
    assert_eq!(sources.connections, all);
    let sources: CentralSources = read(&phone, &Call::KeepTalk { days: 90 });
    assert_eq!(sources.days, 90);
    let _: Operators = read(&phone, &Call::Operators {});

    let text = |text: &str| text.to_owned();
    let _: Memory = read(&phone, &Call::SetInstructions { text: text("Be brief") });
    let _: Memory = read(&phone, &Call::SetInstructions { text: text("Be exact") });
    let before: Versions = read(&phone, &Call::EarlierVersions { note: None });
    assert_eq!(before.versions.first().map(|old| old.text.as_str()), Some("Be brief"));
    let noted = Call::SaveNote {
        note: None,
        text: text("Tea, no milk"),
    };
    let memory: Memory = read(&phone, &noted);
    let note = memory.notes.first().expect("a note").id.clone();
    let memory: Memory = read(&phone, &Call::DeleteNote { note });
    assert!(memory.notes.is_empty());

    let reminder = Automation {
        id: "call-back".into(),
        name: "Call back".into(),
        workspace: String::new(),
        work: Work::Reminder {
            text: "Call back".into(),
            private: false,
        },
        schedule: Schedule::Day {
            at: Moment::of(9, 0),
            days: Vec::new(),
        },
        on: true,
        most_minutes: None,
    };
    let plans: Plans = read(&phone, &Call::SetPlan { automation: reminder });
    assert_eq!(plans.own.len(), 1);
    let plan = || "call-back".to_owned();
    let plans: Plans = read(
        &phone,
        &Call::SwitchPlan {
            plan: plan(),
            on: false,
        },
    );
    assert!(plans.own.iter().all(|entry| !entry.automation.on));
    let plans: Plans = read(&phone, &Call::RemovePlan { plan: plan() });
    assert!(plans.own.is_empty());
    let _: Tasks = read(&phone, &Call::Tasks {});
    let drafts: Drafts = read(&phone, &Call::Drafts {});
    assert!(drafts.drafts.is_empty());
}

#[test]
fn an_iphone_searches_the_conversation_and_deletes_it() {
    let talking = Talking::new("ctr-phone-clear");
    let phone = phone(&talking.served);
    talking.say("Remember the harbour", None, vec![says("Noted.")]);
    let sought = Call::SearchTalk { text: "harbour".into() };
    let found: Entries = read(&phone, &sought);
    assert_eq!(texts(&found.entries), ["user: Remember the harbour"]);
    let cleared: Talk = read(&phone, &Call::ClearTalk {});
    assert!(cleared.entries.is_empty());
    let found: Entries = read(&phone, &sought);
    assert!(found.entries.is_empty());
}

#[test]
fn what_needs_the_mac_itself_stays_with_its_app() {
    let talking = Talking::new("ctr-phone-barred");
    let phone = phone(&talking.served);
    assert_eq!(
        listeners(&talking.served.hub).len(),
        1,
        "the app alone is told of changes"
    );
    let kept = [
        Call::SwitchCentral { on: false },
        Call::Export { next: None },
        Call::SignInOperator { agent: "claude".into() },
        Call::SignOutOperator { agent: "claude".into() },
        Call::ChooseFolders { folders: Vec::new() },
    ];
    for call in kept {
        assert!(phone.addon(CENTRAL, &call, WAIT).is_err(), "{call:?}");
    }
    assert!(talking.served.overview().on);
}
