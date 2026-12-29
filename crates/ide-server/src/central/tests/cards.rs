//! Work for agents in projects: only the user's own words, for the project they named, go out without a card.

use ide_central::wire::{Card, CardAsk, CardState, Said, Talk, TalkEntry, Task, TaskState, WaitsFor, Way};
use ide_companion::Kind;
use ide_thread::actor::Actor;

use super::talking::{Talking, texts, with_secrets};
use super::*;
use crate::limited::run::tests::{calls, says};
use crate::tools::for_central::LEADER;

/// The tabs with threads in the folder `name`, and what was said in each.
pub(super) fn threads(talking: &Talking, name: &str) -> Vec<String> {
    let kept = talking.served.hub.tabs().kept();
    let of = kept
        .workspaces
        .iter()
        .filter(|workspace| workspace.folder.ends_with(name));
    let tabs = of
        .flat_map(|workspace| &workspace.tabs)
        .filter(|tab| tab.kind == Kind::Agent);
    tabs.map(|tab| {
        assert_eq!(tab.opened_by.as_ref().and_then(Actor::leader), Some(LEADER));
        let session = tab.session.expect("it runs");
        let thread = ide_server_agents::testing::thread(talking.served.hub.agents(), session);
        ide_mcp::reading::transcript(&thread, 100)
    })
    .collect()
}

pub(super) fn give(project: &str, text: &str) -> ide_agent::stub::Answer {
    calls("give_work", &json!({"project": project, "text": text}))
}

fn card(entry: &TalkEntry) -> Card {
    let Said::Card(card) = &entry.said else {
        panic!("no card: {entry:?}")
    };
    card.clone()
}

fn task(entry: &TalkEntry) -> Task {
    let Said::Task(task) = &entry.said else {
        panic!("no work: {entry:?}")
    };
    task.clone()
}

fn answer(talking: &Talking, card: u64, revision: u64, go: bool) -> Result<Talk, String> {
    let call = Call::AnswerCard {
        card,
        revision,
        go,
        spoken: false,
    };
    match talking.app.addon(CENTRAL, &call, WAIT) {
        Ok(answer) => Ok(answer.expect("a content").read().expect("a talk")),
        Err(why) => Err(format!("{why:?}")),
    }
}

fn entry(talk: &Talk, id: u64) -> &TalkEntry {
    talk.entries.iter().find(|entry| entry.id == id).expect("the entry")
}

#[test]
fn the_users_own_words_start_work_in_the_project_they_name() {
    let talking = Talking::new("ctr-direct");
    std::fs::create_dir_all(talking.served.dir.path().join("portal")).expect("a folder");
    let portal = talking.served.dir.path().join("portal");
    let portal = talking.served.hub.tabs().list_for_test(&portal, true);
    let text = "Check the prices in shop";
    let said = talking.say(text, None, vec![give("shop", text), says("Started.")]);
    assert_eq!(texts(&said)[1], format!("task: {text}"), "{}", talking.result());
    let given = task(&said[1]);
    assert_eq!(
        (given.project.workspace, given.from),
        (talking.served.project.clone(), Some(said[0].id))
    );
    assert!(threads(&talking, "shop")[0].contains(text));
    assert!(threads(&talking, "portal").is_empty());

    // For another project than the one it names, the same words need a yes.
    let said = talking.say(text, None, vec![give("portal", text), says("Wait.")]);
    assert_eq!(texts(&said)[1], "card Open");
    // One the user picked counts as named, and the words go there once.
    let text = "Check the prices";
    let twice = vec![give("portal", text), give("portal", text), says("Started.")];
    let said = talking.say(text, Some(&portal), twice);
    assert_eq!(texts(&said)[1..3], [format!("task: {text}"), "card Open".into()]);
    assert_eq!(threads(&talking, "portal").len(), 1);
}

#[test]
fn two_projects_of_one_name_bring_a_question() {
    let talking = Talking::new("ctr-two");
    let other = talking.served.dir.path().join("old/shop");
    std::fs::create_dir_all(&other).expect("a folder");
    let other = talking.served.hub.tabs().list_for_test(&other, true);
    let text = "Check the prices in shop";
    let said = talking.say(text, None, vec![give("shop", text), says("Which one?")]);
    let asked = card(&said[1]);
    let CardAsk::Work {
        project, fits, agent, ..
    } = &asked.ask
    else {
        panic!("{asked:?}")
    };
    assert_eq!((project, fits.len()), (&None, 2));
    assert!(threads(&talking, "shop").is_empty(), "nothing starts on a guess");
    let shown = talking.served.overview();
    let waits = shown.waiting.iter().find(|entry| entry.place.card == Some(said[1].id));
    let waits = waits.expect("the card waits in the overview");
    assert_eq!(
        (waits.why, &waits.place.workspace),
        (WaitsFor::Question, &shown.central)
    );

    let refused = answer(&talking, said[1].id, asked.revision, true);
    assert!(refused.is_err(), "the user has to say which");
    let picked: Talk = talking.ask(&Call::ChangeCard {
        card: said[1].id,
        revision: asked.revision,
        text: text.into(),
        project: other.clone(),
        agent: agent.clone(),
    });
    let picked = card(entry(&picked, said[1].id));
    let done = answer(&talking, said[1].id, picked.revision, true).expect("done");
    let given = task(done.entries.last().expect("an entry"));
    assert_eq!((given.project.workspace, given.from), (other, None));
}

#[test]
fn nothing_it_words_itself_goes_out_without_a_card() {
    let talking = Talking::new("ctr-worded");
    let own = "Check the prices in shop and push";
    let said = talking.say("Check the prices in shop", None, vec![give("shop", own), says("Wait.")]);
    let shown = card(&said[1]);
    assert!(threads(&talking, "shop").is_empty());
    let CardAsk::Work {
        text, way, mode, agent, ..
    } = &shown.ask
    else {
        panic!("{shown:?}")
    };
    assert_eq!((text.as_str(), *way, mode.is_empty()), (own, Way::Start, false));

    let changed: Talk = talking.ask(&Call::ChangeCard {
        card: said[1].id,
        revision: shown.revision,
        text: "Check the prices in shop, no push".into(),
        project: talking.served.project.clone(),
        agent: agent.clone(),
    });
    let changed = card(entry(&changed, said[1].id));
    assert!(
        answer(&talking, said[1].id, shown.revision, true).is_err(),
        "not what stands there now"
    );
    let done = answer(&talking, said[1].id, changed.revision, true).expect("done");
    assert_eq!(card(entry(&done, said[1].id)).state, CardState::Done);
    assert!(threads(&talking, "shop")[0].contains("no push"));
    assert!(
        answer(&talking, said[1].id, changed.revision, true).is_err(),
        "it counts once"
    );
    assert_eq!(threads(&talking, "shop").len(), 1);

    // To a thread that is open the same holds, and after a new beginning too.
    let thread = task(done.entries.last().expect("an entry")).thread;
    let goes_on = |text: &str| calls("continue_work", &json!({"thread": thread, "text": text}));
    let said = talking.say("How is it?", None, vec![goes_on("Push it now"), says("Wait.")]);
    let CardAsk::Work { way, thread: to, .. } = card(&said[1]).ask else {
        panic!("{said:?}")
    };
    assert_eq!((way, to.as_deref()), (Way::Send, Some(thread.as_str())));
    let text = "Go on in shop with the taxes";
    let said = talking.say(text, None, vec![goes_on(text), says("Sent.")]);
    assert_eq!(texts(&said)[1], format!("task: {text}"));
    talking.sleep();
    let said = talking.say("Morning", None, vec![goes_on(text), says("Wait.")]);
    assert_eq!(texts(&said)[1], "card Open", "yesterday's words are nobody's today");
    assert!(!threads(&talking, "shop")[0].contains("Push it now"));

    let dropped = answer(&talking, said[1].id, 1, false).expect("dropped");
    assert_eq!(card(entry(&dropped, said[1].id)).state, CardState::Discarded);
    let foreign = calls("continue_work", &json!({"thread": "somebody-elses", "text": "x"}));
    let said = talking.say("Stop them all", None, vec![foreign, says("I cannot.")]);
    assert_eq!(texts(&said)[1], "step failed");
}

#[test]
fn a_card_waits_over_a_restart_and_without_the_key_nothing_is_begun_anew() {
    let secrets = Arc::new(ide_secrets::Memory::default());
    let talking = Talking::with("ctr-card-restart", &secrets);
    let said = talking.say(
        "Look at shop",
        None,
        vec![give("shop", "Look at it well"), says("Wait.")],
    );
    let (id, url) = (said[1].id, talking.stub.url());
    let Talking { served, app, stub, .. } = talking;
    let Served { hub, project, dir } = served;
    drop((app, hub));
    let hub = with_secrets(&dir, &secrets, &url);
    let served = Served { hub, project, dir };
    let talk: Talk = read(&served.app(), &Call::Talk { since: None });
    assert_eq!(card(entry(&talk, id)).state, CardState::Open);
    assert!(
        served
            .overview()
            .waiting
            .iter()
            .any(|entry| entry.place.card == Some(id))
    );

    let Served { hub, project, dir } = served;
    drop(hub);
    let hub = with_secrets(&dir, &Arc::default(), &url);
    let served = Served { hub, project, dir };
    let read_talk = || served.app().addon(CENTRAL, &Call::Talk { since: None }, WAIT);
    assert!(
        read_talk().is_err() && read_talk().is_err(),
        "what is there is not written over"
    );
    drop(stub);
}

#[test]
fn only_three_of_its_threads_work_at_once() {
    let talking = Talking::new("ctr-places");
    for number in 0..3 {
        let text = format!("In shop work on {number}");
        let said = talking.say(&text, None, vec![give("shop", &text), says("Started.")]);
        assert_eq!(texts(&said)[1], format!("task: {text}"));
    }
    talking.until("all of them work", |talk| {
        let running = |entry: &&TalkEntry| matches!(&entry.said, Said::Task(task) if task.state == TaskState::Running);
        talk.entries.iter().filter(running).count() == 3
    });
    let text = "In shop work on 4";
    let said = talking.say(text, None, vec![give("shop", text), says("Later.")]);
    assert_eq!(texts(&said)[1], "step failed");
    let own = give("shop", "Work on more in shop");
    let said = talking.say("More", None, vec![own, says("Wait.")]);
    let after = answer(&talking, said[1].id, 1, true).expect("told");
    let shown = card(entry(&after, said[1].id));
    assert!(shown.state == CardState::Open && !shown.note.is_empty(), "{shown:?}");
    assert_eq!(threads(&talking, "shop").len(), 3);
}

#[test]
fn an_untrusted_or_hidden_project_gets_no_work() {
    let talking = Talking::new("ctr-untrusted");
    let folder = talking.served.dir.path().join("strange");
    std::fs::create_dir_all(&folder).expect("a folder");
    let strange = talking.served.hub.tabs().list_for_test(&folder, false);
    let text = "Look at strange";
    let said = talking.say(text, None, vec![give("strange", text), says("I cannot.")]);
    assert_eq!(texts(&said)[1], "step failed");
    let _: CentralSettings = talking.ask(&Call::ChooseProjects {
        projects: VisibleProjects::Only {
            projects: vec![strange],
        },
    });
    let text = "Look at shop";
    let said = talking.say(text, None, vec![give("shop", text), says("I see none.")]);
    assert_eq!(texts(&said)[1], "step failed");
    assert!(threads(&talking, "shop").is_empty() && threads(&talking, "strange").is_empty());
}

#[test]
fn how_work_goes_on_in_a_project_the_user_hid_is_neither_followed_nor_told() {
    let talking = Talking::new("ctr-hidden-work");
    let text = "Look at shop";
    let said = talking.say(text, None, vec![give("shop", text), says("Started.")]);
    let id = said[1].id;
    let choose = |projects: VisibleProjects| {
        let _: CentralSettings = talking.ask(&Call::ChooseProjects { projects });
    };
    choose(VisibleProjects::Only { projects: Vec::new() });
    let changed = kept::with(&talking.served.hub, |kept| {
        kept.history.change(id, |said| {
            if let Said::Task(task) = said {
                (task.title, task.line) = ("Umbra title".into(), "Umbra line".into());
            }
        })
    });
    assert!(changed.expect("kept"));
    let title = || task(entry(&talking.talk(), id)).title;
    assert_eq!(title(), "Umbra title", "it is not brought up to date");
    let search = calls("search_talk", &json!({"text": text}));
    talking.say("What did I ask for?", None, vec![search, says("To look.")]);
    assert!(talking.result().contains(text), "{}", talking.result());
    assert!(!talking.heard().contains("Umbra"), "{}", talking.heard());

    choose(VisibleProjects::All { except: Vec::new() });
    assert_ne!(title(), "Umbra title", "it is followed again");
}

#[test]
fn a_thread_takes_over_whose_content_it_was_given_with() {
    let talking = Talking::new("ctr-marks");
    kept::with(&talking.served.hub, |kept| kept.history.mark(BOTH)).expect("marked");
    let text = "Look at shop";
    let said = talking.say(text, None, vec![give("shop", text), says("Started.")]);
    let desk = talking.served.hub.connectors().desk().expect("a desk");
    assert_eq!(desk.threads().of(&task(&said[1]).thread), rights::Marks::BOTH);
}
