//! What a look and a run keep to while the automation or its services change around them.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};

use super::*;

/// The automation waits for the feed whose ids these are, daily, so only a test starts it.
fn daily(served: &Served, ids: &Arc<Mutex<Vec<u32>>>) -> (Stub, Automation, Receiver<()>) {
    let (asked, asks) = channel();
    let listed = Arc::clone(ids);
    let (feed, mut automation) = watching_as(served, move || {
        let _ = asked.send(());
        listed.lock().unwrap().clone()
    });
    automation.schedule = served.automation().schedule;
    (feed, automation, asks)
}

fn work(automation: &mut Automation) -> &mut Connected {
    match &mut automation.work {
        Kind::Connected(work) => work,
        other => panic!("{other:?} uses no services"),
    }
}

/// `step` as it posts to `channel`.
fn to(step: &Step, channel: &str) -> Step {
    Step {
        arguments: serde_json::Map::from_iter([("channel".into(), json!(channel))]),
        ..step.clone()
    }
}

impl Served {
    /// Sets `automation` and waits until the server knows what its source has.
    fn set_and_begin(&self, automation: Automation) {
        self.set(automation, APP);
        eventually(WAIT, "the first look", || self.has_begun());
    }

    /// Waits until the server has nothing to do at once.
    fn rests(&self) {
        let is_settled = || {
            let next = self.hub.automations().state().book.next();
            next.is_some_and(|due| due > now())
        };
        eventually(WAIT, "the server to rest", is_settled);
    }

    fn has_begun(&self) -> bool {
        let inbox = self.hub.automations().inbox("a-1").unwrap();
        inbox.lock().unwrap().since().is_some()
    }

    /// The channels it posted to, in their order.
    fn channels(&self) -> Vec<String> {
        let channel = |call: &Value| call["params"]["arguments"]["channel"].as_str().unwrap().to_owned();
        self.sent().iter().map(channel).collect()
    }

    /// Has the tracker refuse what goes to `channel`, or nothing any more.
    fn refuse(&self, channel: Option<&str>) {
        let file = self.dir.path().join("refuses");
        match channel {
            Some(channel) => std::fs::write(file, channel).unwrap(),
            None => std::fs::remove_file(file).unwrap(),
        }
    }
}

#[test]
fn a_daily_one_knows_at_once_what_is_there_and_finds_what_comes_later() {
    let served = Served::new("limited-daily", vec![says(DIGEST), says("A.\nRESULT: x")]);
    let ids = Arc::new(Mutex::new(vec![1]));
    let (_feed, automation, _asks) = daily(&served, &ids);
    served.set_and_begin(automation.clone());
    ids.lock().unwrap().push(2);
    served.set(automation, APP);
    served.rests();
    let last = || served.hub.automations().state().book.last("a-1").cloned();
    assert_eq!(last(), None, "nothing runs outside its time");
    let run = served.run();
    assert_eq!((run.outcome, run.steps.len()), (Outcome::Done, 1), "{run:?}");
    assert!(served.stub.seen()[0].body.contains("Entry 2"));
}

/// The channels posted to by a run in which `refused` fails, and by the next one after `change` of the steps.
fn after_a_failure(name: &str, refused: &str, change: fn(&mut Vec<Step>)) -> Vec<String> {
    let answers = [says(DIGEST), says("A.\nRESULT: x"), says(DIGEST), says("A.\nRESULT: x")];
    let served = Served::new(name, answers.into());
    let ids = Arc::new(Mutex::new(vec![1]));
    let (_feed, mut automation, _asks) = daily(&served, &ids);
    let steps = &mut work(&mut automation).steps;
    *steps = ["#a", "#b"].map(|channel| to(&steps[0], channel)).into();
    served.set_and_begin(automation.clone());
    ids.lock().unwrap().push(2);
    served.refuse(Some(refused));
    let run = served.run();
    assert_eq!((run.outcome, run.steps.len()), (Outcome::Failed, 2), "{run:?}");
    assert_eq!(served.channels(), ["#a", "#b"]);
    served.refuse(None);
    change(&mut work(&mut automation).steps);
    served.set(automation, APP);
    let run = served.run();
    assert_eq!(run.outcome, Outcome::Done, "{run:?}");
    assert_eq!(served.run().output, "Nichts Neues.");
    served.channels().split_off(2)
}

#[test]
fn a_step_that_was_carried_out_stays_so_wherever_it_moves() {
    let first_gone: fn(&mut Vec<Step>) = |steps| drop(steps.remove(0));
    assert!(after_a_failure("limited-sent-second", "#a", first_gone).is_empty());
    assert_eq!(after_a_failure("limited-sent-first", "#b", first_gone), ["#b"]);
    assert_eq!(
        after_a_failure("limited-swapped", "#a", |steps| steps.swap(0, 1)),
        ["#a"]
    );
}

/// A look that finds an entry while `change` happens; whether the automation ran and whether its inbox knows its source.
fn after_a_look(name: &str, change: impl FnOnce(&Served, Automation)) -> (bool, bool) {
    let served = Served::new(name, Vec::new());
    let ids = Arc::new(Mutex::new(vec![1]));
    let (_feed, mut automation, asks) = daily(&served, &ids);
    automation.schedule = Schedule::Minutes { count: 5 };
    let is_idle = || served.hub.automations().state().looking.is_empty();
    served.set_and_begin(automation.clone());
    eventually(WAIT, "its end", is_idle);
    while asks.try_recv().is_ok() {}

    let mut held = ids.lock().unwrap();
    held.push(2);
    {
        let mut state = served.hub.automations().state();
        let mark = state.book.agreed("a-1").unwrap().to_owned();
        state.book.agree("a-1", mark, now());
    }
    served.hub.automations().changed.notify_all();
    asks.recv_timeout(WAIT).expect("it looks");
    change(&served, automation);
    drop(held);
    eventually(WAIT, "the look to end", is_idle);
    let ran = served.hub.automations().state().book.last("a-1").is_some();
    (ran, served.has_begun())
}

#[test]
fn what_a_look_finds_is_dropped_where_the_automation_changed_meanwhile() {
    let renamed = after_a_look("limited-look-renamed", |served, automation| {
        let name = "Other".into();
        served.set(Automation { name, ..automation }, By::Agent);
    });
    assert_eq!(renamed, (false, true), "the changed one was not asked for");
    let moved = after_a_look("limited-look-moved", |served, _| {
        let inbox = served.hub.automations().inbox("a-1").unwrap();
        inbox.lock().unwrap().at("another source").unwrap();
    });
    assert_eq!(moved, (false, false), "the entries are not those of the other source");
}

#[test]
fn a_run_asks_the_model_the_user_agreed_to_although_another_took_its_place() {
    let served = Served::new("limited-model", vec![says(DIGEST), says("A.\nRESULT: x")]);
    let other = Stub::script(Vec::new()).unwrap();
    let ids = Arc::new(Mutex::new(vec![1]));
    let (_feed, automation, asks) = daily(&served, &ids);
    served.set_and_begin(automation);
    served.rests();
    while asks.try_recv().is_ok() {}
    let mut held = ids.lock().unwrap();
    held.push(2);
    served.start(APP).expect("runs");
    asks.recv_timeout(WAIT).expect("it looks");
    served.ask_at(&format!("{}/v1", other.url()));
    drop(held);
    let run = served.ended();
    assert_eq!(run.outcome, Outcome::Done, "{run:?}");
    assert_eq!((served.stub.seen().len(), other.seen().len()), (2, 0));
}
