//! Codex's action commands (E203) against the stand-in app-server: compacting, naming, switching the plan mode,
//! writing `AGENTS.md`, forking into a session to resume, archiving and deleting each go to Codex's own methods.

#![expect(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

mod support;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_session::manage::{ActionPlace, ActionTab, Actions, Done, actions};
use ide_session::{AgentPath, Driver, Launch, SessionId, UserChoices, UserRule};
use ide_thread::{ThreadId, UserMessage};
use support::{Harness, WAIT, folder, logged, stand_in, stand_in_env};

/// A tab that keeps the prompts it was sent and the notices it showed.
#[derive(Default)]
struct Kept {
    sent: RefCell<Vec<String>>,
    told: RefCell<Vec<String>>,
}

impl ActionTab for Kept {
    fn dispatch(&self, message: UserMessage) {
        self.sent.borrow_mut().push(message.text);
    }
    fn notice(&self, text: &str) {
        self.told.borrow_mut().push(text.to_string());
    }
}

/// Waits, playing the main thread, for the answer `call` gives; the reason in words where it failed.
fn answer<T: Send + 'static>(harness: &mut Harness, what: &str, call: impl FnOnce(Done<T>)) -> Result<T, String> {
    let got = Arc::new(Mutex::new(None));
    let put = Arc::clone(&got);
    call(Box::new(move |result| {
        *put.lock().unwrap() = Some(result.map_err(|why| why.0));
    }));
    harness.until_state(what, |_| got.lock().unwrap().is_some());
    got.lock().unwrap().take().unwrap()
}

/// Plays the main thread for `pause`.
fn pause(harness: &mut Harness, pause: Duration) {
    let until = Instant::now() + pause;
    harness.until_state("a pause", |_| Instant::now() >= until);
}

/// A Codex session of the stand-in's scenario `new` in `scratch`, once it opened its thread.
fn codex(harness: &mut Harness, scratch: &std::path::Path, log: &std::path::Path) -> SessionId {
    let mut env = stand_in_env("codex", log);
    env.push(("CODEX_TEST_SCENARIO".into(), "new".into()));
    let path = AgentPath::Codex {
        program: stand_in(),
        version: None,
        shared: false,
    };
    let launch = Launch::new(path, scratch, env, UserChoices::default());
    let session = harness.registry.start(launch, Box::new(UserRule)).unwrap();
    harness.follow(session);
    harness.until_state("the opened thread", |registry| {
        let handle = registry.get(session).and_then(Driver::handle);
        handle.is_some_and(|h| h.is_ready() && h.session_id().is_some())
    });
    session
}

/// Whether the stand-in was sent `method`.
fn sent(log: &std::path::Path, method: &str) -> bool {
    logged(log).iter().any(|line| line["method"] == method)
}

#[test]
fn codex_actions_go_to_its_methods_and_the_plan_mode_switches_for_the_next_turns() {
    let scratch = folder("codex-actions");
    // Archiving forgets the thread in the app's data folder, which is the scratch folder's here.
    ide_core::paths::set_home(scratch.join("home"));
    let log = scratch.join("codex.ndjson");
    let mut harness = Harness::new();
    let session = codex(&mut harness, &scratch, &log);
    let handle = harness.registry.get(session).and_then(Driver::handle).unwrap();
    let tab = Rc::new(Kept::default());
    let shown: Rc<dyn ActionTab> = tab.clone();
    let place = ActionPlace {
        agent: ide_session::agents::Agent::Codex,
        tab: Rc::downgrade(&shown),
        thread_id: ThreadId::new(),
        cwd: scratch.to_path_buf(),
        forget: |_, _| {},
        reach: |_| None,
    };
    let actions: Box<dyn Actions> = actions(Some(&handle), place);

    assert_eq!(answer(&mut harness, "compacting", |done| actions.compact(done)), Ok(()));
    assert!(sent(&log, "thread/compact/start"));
    assert_eq!(
        answer(&mut harness, "naming", |done| actions.rename("Notes", done)),
        Ok(())
    );
    assert!(
        logged(&log)
            .iter()
            .any(|l| l["method"] == "thread/name/set" && l["params"]["name"] == "Notes")
    );

    let deadline = Instant::now() + WAIT;
    while let Err(why) = answer(&mut harness, "planning", |done| actions.plan("", done)) {
        assert!(Instant::now() < deadline, "Codex never listed its plan mode: {why}");
        pause(&mut harness, Duration::from_millis(50));
    }
    assert_eq!(
        answer(&mut harness, "not planning", |done| actions.plan("", done)),
        Ok(())
    );
    assert_eq!(
        answer(&mut harness, "planning a request", |done| actions
            .plan("add tests", done)),
        Ok(())
    );
    assert_eq!(
        *tab.told.borrow(),
        [
            "Codex plant ab jetzt zuerst.",
            "Codex plant nicht mehr zuerst.",
            "Codex plant ab jetzt zuerst."
        ]
    );
    assert_eq!(answer(&mut harness, "init", |done| actions.init(done)), Ok(()));
    let sent_prompts = tab.sent.borrow().clone();
    assert_eq!(sent_prompts.len(), 2, "{sent_prompts:?}");
    assert_eq!(sent_prompts[0], "add tests");
    assert!(sent_prompts[1].contains("AGENTS.md"));

    let fork = answer(&mut harness, "forking", |done| actions.fork(done)).unwrap();
    assert_eq!(fork.session, "thr_fork");
    assert_eq!(fork.agent.as_deref(), Some(ide_session::agents::CODEX_PRESET));
    harness.until_state("the fork let go", |_| sent(&log, "thread/unsubscribe"));

    assert_eq!(answer(&mut harness, "archiving", |done| actions.archive(done)), Ok(()));
    assert!(sent(&log, "thread/archive"));
    assert_eq!(answer(&mut harness, "deleting", |done| actions.delete(done)), Ok(()));
    assert!(sent(&log, "thread/delete"));
    drop(harness.registry.remove(session));
}
