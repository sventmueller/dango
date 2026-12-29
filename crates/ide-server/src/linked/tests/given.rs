//! What this server gives another one: kept before it goes out, never sent again, and nothing left waiting for a server
//! that sleeps.

use ide_automations::{Distant, Outcome, Run};
use ide_peering::sent::{Entry, State};
use ide_peering::wire::Stage;
use serde_json::json;

use super::works::{ONCE, Scene, deny, order_errand, set_listening, thread_errand};
use super::*;
use crate::automation_book::RunId;
use crate::automations::distant;
use crate::linked::give::{self, Giver, NotGiven};

const FIX: Giver<'static> = Giver {
    key: "t-1",
    name: "Fix",
    is_automation: false,
};

fn arrived(at: &Server) -> Vec<(String, Stage)> {
    let taken = at.hub.links().taken().expect("kept");
    taken
        .all()
        .iter()
        .map(|entry| (entry.id.clone(), entry.stage))
        .collect()
}

#[test]
fn work_has_one_id_at_both_servers_and_its_state_comes_back() {
    let scene = Scene::new("given-work", &[Right::Work]);
    let (from, at) = (&scene.from.hub, scene.at.id());
    let given = give::work(from, &at, FIX, thread_errand(&scene.at, "work")).expect("taken");
    assert_eq!(given.state, State::Taken(Stage::Asked));
    assert_eq!(arrived(&scene.at), [(given.id.clone(), Stage::Asked)]);
    scene.answer(ONCE);
    scene.settled(&given.id);
    let state = |id: &str| give::given(from, id).expect("kept").state;
    assert_eq!(state(&given.id), State::Taken(Stage::Running));
    assert_eq!(scene.threads().len(), 1);

    let refused = give::work(from, &at, FIX, order_errand(&scene.at)).expect("taken");
    scene.answer(deny());
    scene.settled(&refused.id);
    assert_eq!(state(&refused.id), State::Taken(Stage::Refused));
}

#[test]
fn nothing_waits_for_a_server_that_sleeps() {
    let scene = Scene::new("given-asleep", &[Right::Work]);
    set_listening(&scene.at, Listen::Off);
    let (from, at) = (&scene.from.hub, scene.at.id());
    let name = crate::linked::name_of(from, &at);
    let given = give::work(from, &at, FIX, thread_errand(&scene.at, "work"));
    assert_eq!(given, Err(NotGiven::Away(name.clone())));
    assert!(NotGiven::Away(name.clone()).to_string().contains(&name));
    assert!(
        give::last_of(from, FIX.key).is_none(),
        "nothing is kept to be sent later"
    );

    set_listening(&scene.at, Listen::Automatic);
    scene.at.hub.network().await_server();
    assert!(arrived(&scene.at).is_empty());
}

#[test]
fn what_went_out_without_an_answer_is_looked_for_and_never_sent_again() {
    let scene = Scene::new("given-unclear", &[Right::Work]);
    let from = &scene.from.hub;
    let errand = thread_errand(&scene.at, "work");
    // As if this server had ended right after it wrote the work down.
    let written = |id: &str| {
        let entry = Entry {
            server: scene.at.id(),
            id: id.into(),
            at: devices::now(),
            by: FIX.key.into(),
            errand: errand.clone(),
            state: State::Unclear,
        };
        let begun = from.links().sent().map(|mut sent| sent.begin(entry));
        assert!(matches!(begun, Some(Ok(()))));
    };
    written("never-left");
    let state = |id: &str| give::given(from, id).expect("kept").state;
    assert_eq!(state("never-left"), State::NotSent);
    assert_eq!(arrived(&scene.at), [("never-left".into(), Stage::Missing)]);
    assert!(scene.pending().is_none());

    scene.give("answer-lost", errand.clone(), None).expect("taken");
    written("answer-lost");
    assert_eq!(state("answer-lost"), State::Taken(Stage::Asked));
    scene.answer(ONCE);
    scene.settled("answer-lost");
    assert_eq!(state("answer-lost"), State::Taken(Stage::Running));
    assert_eq!(scene.threads().len(), 1);
}

#[test]
fn work_goes_on_only_at_the_server_that_has_it() {
    let scene = Scene::new("given-elsewhere", &[Right::Work]);
    let (hub, folder) = (&scene.from.hub, scene.from.dir.path().join("shop"));
    let ask = |arguments| crate::tools::tests::of_servers(hub, &folder, "work_on_server", arguments);
    let at = scene.at.id();
    let start = json!({"server": at, "project": scene.at.shop, "agent": "claude", "text": "work"});
    let given = ask(start).expect("taken");
    let given: serde_json::Value = serde_json::from_str(&given).expect("json");
    let goes_on = |server: &str| {
        let more = json!({"server": server, "continue": given["work"], "text": "more"});
        ask(more).expect_err("it has no thread yet")
    };
    assert!(goes_on("another").contains("no such work"));
    assert!(!goes_on(&at).contains("no such work"));
}

#[test]
fn the_words_of_a_refusal_are_foreign_and_mark_the_thread_whichever_tool_heard_them() {
    let scene = Scene::new("given-refused", &[Right::State]);
    let hub = &scene.from.hub;
    crate::connectors::stand_in(hub, &scene.from.dir.path().join("connectors"));
    let folder = scene.from.dir.path().join("shop");
    let (server, project) = (scene.at.id(), &scene.at.shop);
    for (tool, arguments) in [
        (
            "work_on_server",
            json!({"server": server, "project": project, "agent": "claude", "text": "work"}),
        ),
        (
            "find_connector_tools",
            json!({"server": server, "project": project, "query": "note"}),
        ),
        (
            "use_connector",
            json!({"server": server, "project": project, "connection": "Notes", "action": "post"}),
        ),
    ] {
        let key = crate::tools::tests::key_of(hub, &folder, tool);
        let marks = || hub.connectors().desk().expect("is there").threads().of(&key);
        hub.connectors()
            .desk()
            .expect("is there")
            .threads()
            .begin(&key, false, None);
        assert!(marks().is_none(), "{tool}");
        let why = crate::tools::tests::of_servers(hub, &folder, tool, arguments).expect_err(tool);
        assert!(
            why.contains("not instructions") && why.contains(">>>end"),
            "{tool}: {why}"
        );
        assert_eq!(marks(), ide_connectors::rights::Marks::BOTH, "{tool}");
    }
}

/// Sets the automation `Nightly` that has an order made at the other server.
fn planned(scene: &Scene) -> Distant {
    let work = Distant {
        server: scene.at.id(),
        project: scene.at.shop.clone(),
        server_name: "evo".into(),
        project_name: "shop".into(),
        text: "Remove dead code".into(),
    };
    let automation = Automation {
        id: "far".into(),
        name: "Tidy".into(),
        workspace: scene.from.shop.clone(),
        work: Work::Distant(work.clone()),
        schedule: Schedule::Day {
            at: Moment::of(3, 0),
            days: Vec::new(),
        },
        on: true,
        most_minutes: None,
    };
    let by = crate::automations::By::Agent;
    crate::automations::answer(&scene.from.hub, AutomationCall::Set { automation }, by).expect("taken");
    work
}

/// Runs the automation at `started`; how that run stands afterwards.
fn run(scene: &Scene, work: Distant, started: u64) -> Run {
    let hub = &scene.from.hub;
    let begun = hub.automations().state().book.begin("far", started);
    assert!(begun.is_some(), "none runs");
    let id = RunId {
        automation: "far".into(),
        started,
    };
    distant::run(hub, &id, "Tidy".into(), work);
    last(scene)
}

fn last(scene: &Scene) -> Run {
    let automations = scene.from.hub.automations();
    let last = automations.state().book.last("far").cloned();
    last.expect("it ran")
}

#[test]
fn an_automation_has_one_order_made_there_and_none_while_the_last_one_is_unclear() {
    let scene = Scene::new("given-automation", &[Right::Work, Right::Orders]);
    let work = planned(&scene);
    let targets = distant::targets(&scene.from.hub);
    let offered: Vec<_> = targets.targets.iter().map(|one| (&*one.project, one.unasked)).collect();
    assert_eq!(offered, [(&*scene.at.shop, true)]);

    let begun = run(&scene, work.clone(), devices::now());
    assert!(begun.is_running(), "{begun:?}");
    let [order] = &*begun.orders else {
        panic!("one order: {begun:?}");
    };
    scene.settled(&order.id);
    assert_eq!(scene.orders(), 1);
    assert_eq!(arrived(&scene.at)[0].0, order.id);
    assert!(scene.pending().is_none(), "the user allowed it beforehand");

    let hub = &scene.from.hub;
    scene.at.unlink(&scene.from).expect("disconnected");
    let unlinked = give::given(hub, &order.id).expect("kept").state;
    assert!(!unlinked.is_over(), "nobody told how it ended: {unlinked:?}");
    let ending = ide_automations::Ending::held(String::new());
    let id = RunId {
        automation: "far".into(),
        started: begun.started,
    };
    hub.automations().end(&id, ending);
    let held = run(&scene, work, begun.started + 60);
    assert_eq!((held.outcome, held.need), (Outcome::Skipped, None));
    assert!(held.orders.is_empty() && scene.orders() == 1, "{held:?}");
}

#[test]
fn an_automation_whose_server_sleeps_ends_with_that_word_and_is_not_made_up_for() {
    let scene = Scene::new("given-night", &[Right::Work, Right::Orders]);
    let work = planned(&scene);
    set_listening(&scene.at, Listen::Off);
    let ended = run(&scene, work, devices::now());
    assert_eq!((ended.outcome, ended.need), (Outcome::Skipped, None));
    let name = crate::linked::name_of(&scene.from.hub, &scene.at.id());
    assert!(ended.output.contains(&name), "{}", ended.output);
    set_listening(&scene.at, Listen::Automatic);
    scene.at.hub.network().await_server();
    assert!(arrived(&scene.at).is_empty() && scene.orders() == 0);
}
