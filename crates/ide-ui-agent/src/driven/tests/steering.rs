//! A message for the turn that runs whose answer was lost, asked after under its id.

use std::path::{Path, PathBuf};

use ide_session::SendError;

use super::*;
use crate::flow;
use crate::headless::Headless;

/// A tab on `slow` with its outbox in `file`, its session started.
pub(super) fn tab_on(slow: &Rc<Slow>, file: PathBuf) -> Rc<Headless> {
    tab_with(slow, file, true)
}

/// As [`tab_on`], where the sessions run a prompt at most once if `once`.
pub(super) fn tab_with(slow: &Rc<Slow>, file: PathBuf, once: bool) -> Rc<Headless> {
    slow.once.set(once);
    let launch = |_| {
        let script = ide_session::Script::new(Vec::new());
        Launch::new(
            ide_session::AgentPath::Scripted(script),
            std::env::temp_dir(),
            Vec::new(),
            ide_session::UserChoices::default(),
        )
    };
    let tab = Headless::open(
        ide_thread::ThreadId::new(),
        std::env::temp_dir(),
        slow.clone(),
        Box::new(launch),
        file,
    );
    tab.start();
    tab
}

/// A tab whose message `into` went to the running turn and was not answered, its outbox in `dir`.
fn unclear_tab(slow: &Rc<Slow>, dir: &Path) -> Rc<Headless> {
    let tab = tab_on(slow, dir.join("outbox.json"));
    slow.answering.set(Answering::Later);
    flow::deliver(&*tab, message("into"));
    slow.answer_later(|_| Err(Unreached::Unanswered));
    assert_eq!(tab.unclear(), ["into"]);
    tab
}

pub(super) fn given_back(tab: &Headless) -> Vec<String> {
    tab.shown().given_back.iter().map(|m| m.text.clone()).collect()
}

#[test]
fn either_answer_settles_a_prompt_asked_after() {
    let taken = |id: Option<&str>| Ok(Reply::Steered(Ok(id.map(str::to_owned))));
    assert_eq!(handed(taken(Some("m1"))), Ok(Handed::Out(Some("m1".into()))));
    assert_eq!(handed(Ok(Reply::Done)), Ok(Handed::Out(None)));
    let turn: TurnId = serde_json::from_str("4").unwrap();
    assert_eq!(handed(Ok(Reply::Sent(Ok(turn)))), Ok(Handed::Turn(turn)));
    let refused = || SendError::Refused("no".into());
    let why = Unsent::Refused(Explained("no".into()));
    assert_eq!(handed(Ok(Reply::Steered(Err(refused())))), Err(why.clone()));
    assert_eq!(handed(Ok(Reply::Sent(Err(refused())))), Err(why));
    assert!(matches!(handed(Err(Unreached::Unanswered)), Err(Unsent::Unclear(_))));
    assert!(matches!(handed(Err(Unreached::Unknowable)), Err(Unsent::Unknowable(_))));
}

#[test]
fn a_message_for_the_running_turn_is_asked_after_as_one_under_its_id_and_settled_by_any_answer() {
    type Answer = fn() -> Result<Reply, Unreached>;
    let cases: [(&str, Answer, bool, bool); 5] = [
        ("delivered", || Ok(Reply::Steered(Ok(Some("m1".into())))), false, false),
        ("kept by the server", || Ok(Reply::Done), false, false),
        (
            "refused",
            || Ok(Reply::Steered(Err(SendError::Refused("no".into())))),
            false,
            true,
        ),
        ("unclear again", || Err(Unreached::Unanswered), true, false),
        ("unclear for good", || Err(Unreached::Unknowable), false, true),
    ];
    for (name, answer, unclear, back) in cases {
        let dir = ide_core::testing::scratch("steer-again");
        let slow = Slow::new();
        let tab = unclear_tab(&slow, dir.path());
        tab.retry_unclear();
        assert!(
            matches!(slow.later.borrow().as_slice(), [(Command::Steer(m), _)] if m.text == "into"),
            "{name}: for the running turn again"
        );
        let ids = slow.ids.borrow().clone();
        assert!(
            matches!(ids.as_slice(), [Some(first), Some(again)] if first == again),
            "{name}: {ids:?}"
        );
        slow.answer_later(|_| answer());
        assert_eq!(!tab.unclear().is_empty(), unclear, "{name}");
        assert_eq!(!given_back(&tab).is_empty(), back, "{name}");
    }
}

/// A tab that follows a session it did not start, with the message `into` sent there and not answered.
fn unclear_follower(slow: &Rc<Slow>, dir: &Path) -> Rc<Headless> {
    let tab = tab_on(slow, dir.join("outbox.json"));
    let attach = Attach {
        session: started(slow).id(),
        badge: String::new(),
        title: String::new(),
        sessions: slow.clone(),
    };
    let follower = Rc::clone(&tab);
    Driven::subscribe_then(&attach, move |driven| {
        let source = crate::source::Source::Driven(driven.expect("the session runs"));
        let replaced = flow::Shell::state(&*follower).borrow_mut().started(source);
        replaced.end();
    });
    slow.answering.set(Answering::Later);
    flow::deliver(&*tab, message("into"));
    slow.answer_later(|_| Err(Unreached::Unanswered));
    assert_eq!(tab.unclear(), ["into"]);
    tab
}

#[test]
fn a_message_to_a_session_the_tab_follows_is_asked_after_once_the_connection_is_back() {
    let turn: TurnId = serde_json::from_str("4").unwrap();
    let dir = ide_core::testing::scratch("follow-again");
    let slow = Slow::new();
    let tab = unclear_follower(&slow, dir.path());
    tab.link_changed();
    let ids = slow.ids.borrow().clone();
    assert!(
        matches!(ids.as_slice(), [Some(first), Some(again)] if first == again),
        "{ids:?}"
    );
    slow.answer_later(|_| Ok(Reply::Sent(Ok(turn))));
    assert!(tab.unclear().is_empty() && given_back(&tab).is_empty());
    assert!(
        !flow::Shell::state(&*tab).borrow().holds_prompts(),
        "its turn is the session's"
    );
}

#[test]
fn a_message_to_a_followed_session_nobody_can_tell_of_goes_back_to_the_user() {
    let dir = ide_core::testing::scratch("follow-gone");
    let slow = Slow::new();
    let tab = unclear_follower(&slow, dir.path());
    flow::give_up_unclear(&*tab);
    assert!(tab.unclear().is_empty());
    assert_eq!(given_back(&tab), ["into"]);
}

#[test]
fn a_message_the_session_never_saw_goes_out_once_though_its_turn_ended_meanwhile() {
    let dir = ide_core::testing::scratch("steer-late");
    let slow = Slow::new();
    let tab = unclear_tab(&slow, dir.path());
    slow.answering.set(Answering::AtOnce);
    tab.retry_unclear();
    assert!(tab.unclear().is_empty() && given_back(&tab).is_empty());
    let session = tab.session().expect("a session");
    let mut registry = slow.registry.borrow_mut();
    registry.flush(session);
    let thread = registry.get(session).expect("it runs").thread();
    let sent = (thread.entries(&ide_thread::Lane::Main).iter())
        .filter(|entry| matches!(&entry.kind, ide_thread::EntryKind::UserMessage(m) if m.text == "into"))
        .count();
    assert_eq!(sent, 1);
}

#[test]
fn an_outbox_of_the_version_before_asks_as_for_a_prompt_and_takes_the_answer_its_message_got() {
    let dir = ide_core::testing::scratch("steer-older");
    let slow = Slow::new();
    drop(unclear_tab(&slow, dir.path()));
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("outbox.json")).unwrap()).unwrap();
    let pending = saved["pending"][0].as_object_mut().expect("the unclear message");
    assert!(pending.remove("steered").is_some(), "this version says what it was");
    let older = dir.path().join("older.json");
    std::fs::write(&older, serde_json::to_vec(&saved).unwrap()).unwrap();

    let tab = tab_on(&slow, older);
    assert!(matches!(slow.later.borrow().as_slice(), [(Command::Send(p), _)] if p.message.text == "into"));
    slow.answer_later(|_| Ok(Reply::Steered(Ok(Some("m1".into())))));
    assert!(tab.unclear().is_empty(), "the server had taken it into its turn");
    assert!(given_back(&tab).is_empty());
}
