use std::cell::{Cell, RefCell};
use std::sync::Arc;

use super::*;

mod keeping;
mod steering;

/// How the registry in the tests answers prompts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Answering {
    AtOnce,
    /// It does not answer in time, as a server's may not.
    Silent,
    /// Its server is not connected.
    Unreachable,
    /// It answers once [`Slow::answer_later`] runs, as a registry in another process does.
    Later,
}

/// A command waiting for its answer, with what takes it.
type Waiting = (Command, Then<Result<Reply, Unreached>>);

/// The app's registry as the tabs reach it, which can answer late or not at all as a server's may.
struct Slow {
    registry: RefCell<ide_session::Registry>,
    /// Hears each time a session has something new.
    woken: std::sync::mpsc::Receiver<()>,
    answering: Cell<Answering>,
    later: RefCell<Vec<Waiting>>,
    /// Whether it runs a command sent again under its id at most once, as a server does.
    once: Cell<bool>,
    /// The ids the prompts were sent under, in their order.
    ids: RefCell<Vec<Option<String>>>,
    answered: RefCell<Vec<String>>,
}

impl Slow {
    fn new() -> Rc<Slow> {
        let (tell, woken) = std::sync::mpsc::channel();
        let wake: Arc<dyn ide_session::Wake> = Arc::new(move |_: SessionId| {
            let _ = tell.send(());
        });
        Rc::new(Slow {
            woken,
            registry: RefCell::new(ide_session::Registry::new(ide_process::Supervisor::new(), wake)),
            answering: Cell::new(Answering::AtOnce),
            later: RefCell::default(),
            once: Cell::new(false),
            ids: RefCell::default(),
            answered: RefCell::default(),
        })
    }

    /// Answers what waits, in the order it was asked, with `reply` in place of each.
    fn answer_later(&self, reply: impl Fn(&Command) -> Result<Reply, Unreached>) {
        let waiting = std::mem::take(&mut *self.later.borrow_mut());
        for (command, done) in waiting {
            done(reply(&command));
        }
    }
}

impl Sessions for Slow {
    fn command(&self, session: SessionId, command: Command) -> Option<Reply> {
        self.registry
            .borrow_mut()
            .get_mut(session)
            .map(|driver| driver.apply(command))
    }

    fn ask(&self, session: SessionId, command: Command) -> Result<Reply, Unreached> {
        let prompt = matches!(command, Command::Send(_) | Command::Steer(_));
        match self.answering.get() {
            Answering::Silent if prompt => Err(Unreached::Unanswered),
            Answering::Unreachable if prompt => Err(Unreached::Unreachable),
            _ => self.command(session, command).ok_or(Unreached::Gone),
        }
    }

    fn ask_then(
        &self,
        session: SessionId,
        command: Command,
        once: Option<String>,
        done: Then<Result<Reply, Unreached>>,
    ) {
        if matches!(command, Command::Send(_) | Command::Steer(_)) {
            self.ids.borrow_mut().push(once);
        }
        match self.answering.get() {
            Answering::Later => self.later.borrow_mut().push((command, done)),
            _ => done(self.ask(session, command)),
        }
    }

    fn runs_once(&self, _session: SessionId) -> bool {
        self.once.get()
    }

    fn with_local_driver(&self, session: SessionId, f: &mut dyn FnMut(&mut Driver)) -> bool {
        self.registry.borrow_mut().get_mut(session).map(f).is_some()
    }

    fn start(&self, launch: Launch) -> Result<SessionId, LaunchError> {
        self.registry
            .borrow_mut()
            .start(launch, Box::new(ide_session::UserRule))
    }

    fn end(&self, session: SessionId) {
        self.registry.borrow_mut().remove(session);
    }

    fn answered(&self, _session: SessionId, request: &str) {
        self.answered.borrow_mut().push(request.to_owned());
    }
}

fn message(text: &str) -> UserMessage {
    UserMessage {
        text: text.into(),
        ..UserMessage::default()
    }
}

fn started(slow: &Rc<Slow>) -> Driven {
    let sessions: Rc<dyn Sessions> = slow.clone();
    let launch = Launch::new(
        ide_session::AgentPath::Scripted(ide_session::Script::new(Vec::new())),
        std::env::temp_dir(),
        Vec::new(),
        ide_session::UserChoices::default(),
    );
    let (driven, _) = Driven::start(&sessions, launch).unwrap();
    driven
}

/// What `send` hands its `done`, which a registry in this process does at once.
fn sent<T: 'static>(send: impl FnOnce(Box<dyn FnOnce(Result<T, Unsent>)>)) -> Option<Result<T, Unsent>> {
    let heard = Rc::new(RefCell::new(None));
    let into = Rc::clone(&heard);
    send(Box::new(move |result| *into.borrow_mut() = Some(result)));
    heard.borrow_mut().take()
}

#[test]
fn a_message_the_registry_did_not_answer_in_time_is_unclear_and_one_to_a_gone_session_refused() {
    let slow = Slow::new();
    let driven = started(&slow);
    slow.answering.set(Answering::Silent);
    let a = sent(|done| driven.send_then(message("a"), None, done));
    assert!(matches!(a, Some(Err(Unsent::Unclear(_)))));
    let b = sent(|done| driven.steer_then(message("b"), None, done));
    assert!(matches!(b, Some(Err(Unsent::Unclear(_)))));
    slow.answering.set(Answering::AtOnce);
    slow.end(driven.id());
    let c = sent(|done| driven.send_then(message("c"), None, done));
    assert_eq!(c, Some(Err(Unsent::Refused(gone()))));
    let d = sent(|done| driven.steer_then(message("d"), None, done));
    assert_eq!(d, Some(Err(Unsent::Refused(gone()))));
}

#[test]
fn a_message_to_a_server_that_is_not_connected_did_not_go_out_and_says_why() {
    let slow = Slow::new();
    let driven = started(&slow);
    slow.answering.set(Answering::Unreachable);
    let sent = sent(|done| driven.send_then(message("a"), Some("p-1".into()), done));
    assert_eq!(sent, Some(Err(Unsent::Refused(unreachable()))));
    assert_ne!(unreachable(), gone(), "a server out of reach is not an ended session");
}

#[test]
fn a_prompt_whose_answer_comes_later_is_handed_over_only_then() {
    let slow = Slow::new();
    let driven = started(&slow);
    slow.answering.set(Answering::Later);
    let heard = Rc::new(RefCell::new(None));
    let into = Rc::clone(&heard);
    driven.prompt_then(
        Prompt {
            message: message("a"),
            ..Prompt::default()
        },
        Some("p-1".into()),
        move |turn| *into.borrow_mut() = Some(turn),
    );
    assert!(heard.borrow().is_none(), "the main thread did not wait");
    slow.answer_later(|_| Err(Unreached::Unanswered));
    assert!(matches!(heard.borrow_mut().take(), Some(Err(Unsent::Unclear(_)))));
}

#[test]
fn an_answer_under_way_counts_as_given_and_is_recorded_once_the_session_took_it() {
    let slow = Slow::new();
    let driven = started(&slow);
    slow.answering.set(Answering::Later);
    assert_eq!(driven.answer_option("r1", Some(0)), Ok(()));
    assert!(slow.answered.borrow().is_empty());
    slow.answer_later(|_| Ok(Reply::Answered(Ok(()))));
    assert!(
        slow.answered.borrow().is_empty(),
        "the tab's own session records nothing for an order"
    );
    slow.answering.set(Answering::AtOnce);
    assert!(driven.answer_option("r2", Some(0)).is_err(), "no such request waits");
}

#[test]
fn a_mode_switch_hands_on_whether_it_took() {
    let slow = Slow::new();
    let driven = started(&slow);
    let heard = Rc::new(RefCell::new(None));
    let into = Rc::clone(&heard);
    driven.set_mode_then("plan", move |result| *into.borrow_mut() = Some(result));
    assert!(heard.borrow().is_some(), "a registry in this process answers at once");
    slow.end(driven.id());
    let into = Rc::clone(&heard);
    driven.set_mode_then("plan", move |result| *into.borrow_mut() = Some(result));
    assert_eq!(heard.borrow_mut().take(), Some(Err(gone())));
}

#[test]
fn a_prompt_sent_again_under_its_id_carries_what_it_carried_the_first_time_until_it_settled() {
    let slow = Slow::new();
    let driven = started(&slow);
    slow.answering.set(Answering::Later);
    let mut first = Prompt::new("a");
    first.schema = Some(serde_json::json!({"type": "object"}));
    driven.prompt_then(first.clone(), Some("p1".into()), drop);
    slow.answer_later(|_| Err(Unreached::Unanswered));
    driven.prompt_again(message("typed again"), Vec::new(), "p1".into(), drop);
    let again = slow.later.borrow_mut().pop().map(|(command, _)| command);
    assert!(
        matches!(again, Some(Command::Send(prompt)) if prompt == first),
        "the same prompt"
    );
    driven.prompt_again(message("a"), Vec::new(), "p1".into(), drop);
    slow.answer_later(|_| Ok(Reply::Sent(Ok(serde_json::from_str("1").unwrap()))));
    driven.prompt_again(message("b"), Vec::new(), "p1".into(), drop);
    let settled = slow.later.borrow_mut().pop().map(|(command, _)| command);
    assert!(
        matches!(settled, Some(Command::Send(prompt)) if prompt.schema.is_none() && prompt.message.text == "b"),
        "settled: nothing kept"
    );
}

#[test]
fn a_subscription_through_a_registry_that_answers_later_arrives_later() {
    let slow = Slow::new();
    let driven = started(&slow);
    let attach = Attach {
        session: driven.id(),
        badge: "Auftrag".into(),
        title: "t".into(),
        sessions: slow.clone(),
    };
    let heard = Rc::new(RefCell::new(None));
    let into = Rc::clone(&heard);
    Driven::subscribe_then(&attach, move |driven| {
        *into.borrow_mut() = Some(driven.map(|d| d.badge().to_owned()))
    });
    assert_eq!(heard.borrow_mut().take(), Some(Some("Auftrag".to_owned())));
}

#[test]
fn whoever_waits_for_an_answer_hears_what_came_of_it_once_the_session_said_it() {
    let slow = Slow::new();
    let driven = started(&slow);
    slow.answering.set(Answering::Later);
    let heard = Rc::new(RefCell::new(None));
    let into = Rc::clone(&heard);
    driven.on_answered("r1", Box::new(move |receipt| *into.borrow_mut() = Some(receipt)));
    assert_eq!(driven.answer_option("r1", Some(0)), Ok(()));
    assert!(heard.borrow().is_none(), "the session has not said it yet");
    slow.answer_later(|_| Ok(Reply::Answered(Ok(()))));
    assert_eq!(heard.borrow_mut().take(), Some(Ok(())));
    slow.answering.set(Answering::AtOnce);
    let into = Rc::clone(&heard);
    driven.on_answered("r2", Box::new(move |receipt| *into.borrow_mut() = Some(receipt)));
    assert!(driven.answer_option("r2", Some(0)).is_err());
    assert!(matches!(heard.borrow_mut().take(), Some(Err(Unsent::Refused(_)))));
}

#[cfg(feature = "checkpoints")]
#[test]
fn a_prompt_sent_again_after_a_restart_carries_the_unsaved_contents_its_outbox_kept() {
    let slow = Slow::new();
    let driven = started(&slow);
    slow.answering.set(Answering::Later);
    let buffers = vec![(std::path::PathBuf::from("/work/a.rs"), b"fn main() {}".to_vec())];
    driven.prompt_again(message("a"), buffers.clone(), "p1".into(), drop);
    let again = slow.later.borrow_mut().pop().map(|(command, _)| command);
    assert!(matches!(again, Some(Command::Send(prompt)) if prompt.buffers == buffers));
}

/// A recording played in `slow`'s registry, as the self-test plays one into an AI tab.
fn replayed(slow: &Rc<Slow>) -> Driven {
    let sessions: Rc<dyn Sessions> = slow.clone();
    let cwd = std::env::temp_dir();
    let thread = Thread::new(ide_thread::ThreadId::new(), ide_session::agents::CLAUDE, &cwd);
    let launch = Launch::new(
        ide_session::stand_in::replay_path(thread),
        cwd,
        Vec::new(),
        ide_session::UserChoices::default(),
    );
    Driven::start(&sessions, launch).unwrap().0
}

/// Plays recorded `lines` into `driven`'s recording; the thread then.
fn play(driven: &Driven, lines: &str) -> Arc<Thread> {
    let played = driven.with_local(|driver| {
        driver.feed(lines);
        driver.take(driven.subscriber).map(|batch| batch.thread)
    });
    played.flatten().expect("the recording plays in this process")
}

/// The lines of `recording` up to the first that holds `marker`.
fn until(recording: &str, marker: &str) -> String {
    let lines: Vec<&str> = recording.lines().collect();
    let end = lines.iter().position(|line| line.contains(marker)).map_or(0, |n| n + 1);
    lines[..end].join("\n")
}

#[test]
fn a_compaction_the_session_reports_counts_as_work() {
    const STATUS: &str = r#"{"type":"system","subtype":"status","status":"compacting","session_id":"s","uuid":"u"}"#;
    let slow = Slow::new();
    let thread = play(&replayed(&slow), STATUS);
    assert_eq!(thread.activity(), Some(ide_thread::Activity::Compacting));
    assert!(thread.busy());
}

#[test]
fn a_question_and_a_plan_the_session_asks_wait_for_answers() {
    const COMPACTION: &str = include_str!("../../../ide-claude/tests/fixtures/compaction.ndjson");
    const RETRY: &str = include_str!("../../../ide-claude/tests/fixtures/api_retry.ndjson");
    const QUESTION: &str = include_str!("../../../ide-claude/tests/fixtures/recorded_question.ndjson");
    const PLAN: &str = include_str!("../../../ide-claude/tests/fixtures/plan_todos.ndjson");
    let slow = Slow::new();
    let driven = replayed(&slow);
    play(&driven, COMPACTION);
    play(&driven, RETRY);
    play(&driven, &until(QUESTION, "\"subtype\":\"can_use_tool\""));
    let thread = play(&driven, &until(PLAN, "\"request_id\":\"perm-plan\""));
    assert!(
        thread.pending_requests().len() >= 2,
        "{} pending",
        thread.pending_requests().len()
    );
}
