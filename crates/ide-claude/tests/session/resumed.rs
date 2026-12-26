//! The prompts of a session that goes on with an earlier conversation.

use super::*;

#[test]
fn the_first_prompt_after_a_resume_can_be_rewound_to() {
    let dir = scratch("rewind-after-resume");
    let mut launch = stand_in(
        &dir,
        json!({"subscriptionType": "pro", "apiProvider": "firstParty"}),
        &[],
    );
    launch.resume = Some("s-1".into());
    let mut thread = Thread::new(ThreadId::new(), "claude", launch.cwd.clone());
    thread.apply_all([
        ide_thread::Update::Session("s-1".into()),
        ide_thread::Update::Put {
            lane: Lane::Main,
            key: Some("user:u-1".into()),
            at: std::time::SystemTime::UNIX_EPOCH,
            entry: EntryKind::UserMessage(UserMessage {
                text: "Earlier".into(),
                ..UserMessage::default()
            }),
        },
        ide_thread::Update::Chain {
            key: "user:u-1".into(),
            uuid: "u-1".into(),
            follows: None,
        },
    ]);
    let supervisor = Supervisor::new();
    let session = Session::start(&supervisor, &launch, thread, |_| {}).unwrap();
    session
        .send(UserMessage {
            text: "Next".into(),
            ..UserMessage::default()
        })
        .unwrap();
    let next = || {
        session.with_thread(|t| {
            t.entries(&Lane::Main)
                .iter()
                .find(|e| matches!(&e.kind, EntryKind::UserMessage(m) if m.text == "Next"))
                .map(|e| e.id)
        })
    };
    eventually(WAIT, "the prompt on the timeline", || next().is_some());
    let rewind = session.with_thread(next_rewind);
    assert_eq!(rewind.as_deref(), Some("u-1"));
    session.close_input();
}

/// Where a rewind to before the last prompt of `thread` would branch off.
fn next_rewind(thread: &Thread) -> Option<String> {
    let prompt = thread.entries(&Lane::Main).last()?;
    thread.rewind_before(prompt.id).map(|rewind| rewind.fork_at)
}
