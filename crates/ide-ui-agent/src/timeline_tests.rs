use super::*;
use ide_thread::{Thought, ToolCall, ToolKind, ToolView, UserMessage};

#[test]
fn only_a_claude_tab_offers_signing_in_with_claude() {
    use crate::acp::Agent;
    let claude = Abilities::of(&Agent::Claude, false);
    assert!(claude.signs_in_by_terminal && claude.backgrounds);
    assert!(!Abilities::of(&Agent::Claude, true).backgrounds);
    for agent in [Agent::Codex, Agent::OpenCode] {
        let abilities = Abilities::of(&agent, false);
        assert!(!abilities.signs_in_by_terminal && !abilities.backgrounds, "{agent:?}");
    }
}

#[test]
fn a_key_opens_the_main_part_of_a_card() {
    let mut thread = Thread::new(ide_thread::ThreadId::from("t"), "test", "/tmp");
    let mut part_of = |entry: EntryKind| {
        thread.apply(ide_thread::Update::Put {
            lane: ide_thread::Lane::Main,
            key: None,
            at: std::time::UNIX_EPOCH,
            entry,
        });
        main_part(thread.entries(&ide_thread::Lane::Main).last().unwrap())
    };
    let mut call = ToolCall::new("c", "Task", ToolKind::Other);
    assert_eq!(part_of(EntryKind::ToolCall(call.clone())), Some(Part::Output));
    call.view = ToolView::Agent {
        description: "look".into(),
        agent_type: None,
        prompt: String::new(),
        background: false,
    };
    assert_eq!(part_of(EntryKind::ToolCall(call)), Some(Part::Subagent));
    let thought = Thought {
        text: "hm".into(),
        duration: None,
        streaming: false,
    };
    assert_eq!(part_of(EntryKind::Thought(thought)), Some(Part::Thought));
    assert_eq!(part_of(EntryKind::UserMessage(UserMessage::default())), None);
}
