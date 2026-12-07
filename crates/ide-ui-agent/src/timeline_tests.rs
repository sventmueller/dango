use super::*;
use ide_thread::{HookOutcome, Notice, ThreadId, Update, UserMessage};

fn hook(thread: &mut Thread, id: &str, outcome: HookOutcome) {
    thread.apply(Update::Put {
        lane: Lane::Main,
        key: Some(format!("hook:{id}")),
        at: std::time::UNIX_EPOCH,
        entry: EntryKind::Notice(Notice::Hook {
            id: id.into(),
            name: "PostToolUse:Bash".into(),
            event: "PostToolUse".into(),
            output: String::new(),
            exit_code: None,
            outcome,
        }),
    });
}

fn prompt(thread: &mut Thread) {
    thread.apply(Update::Put {
        lane: Lane::Main,
        key: None,
        at: std::time::UNIX_EPOCH,
        entry: EntryKind::UserMessage(UserMessage::default()),
    });
}

#[test]
fn hooks_that_ran_fine_get_no_row_before_or_after_a_prompt() {
    let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
    hook(&mut thread, "start", HookOutcome::Success);
    hook(&mut thread, "failed", HookOutcome::Error);
    assert_eq!(shown(&thread, false).len(), 1, "only the failed hook shows");
    prompt(&mut thread);
    hook(&mut thread, "a", HookOutcome::Success);
    hook(&mut thread, "b", HookOutcome::Success);
    assert_eq!(shown(&thread, false).len(), 2, "the failed hook and the prompt");
}

#[test]
fn running_hooks_get_no_row_until_they_fail() {
    let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
    prompt(&mut thread);
    hook(&mut thread, "b", HookOutcome::Running);
    assert_eq!(shown(&thread, false).len(), 1);
    hook(&mut thread, "b", HookOutcome::Success);
    assert_eq!(shown(&thread, false).len(), 1);
    hook(&mut thread, "c", HookOutcome::Running);
    assert_eq!(shown(&thread, false).len(), 1);
    hook(&mut thread, "c", HookOutcome::Error);
    assert_eq!(shown(&thread, false).len(), 2);
}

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
