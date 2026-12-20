use std::time::{Duration, SystemTime};

use super::*;
use crate::model::{
    AgentMessage, BackgroundKind, Lane, OutputTail, STREAMED_OUTPUT, TaskStatus, Thought, ThreadId, ToolCall, ToolKind,
    ToolStatus,
};
use crate::update::{BackgroundPatch, ToolPatch, Update};

const PIECES: [&str; 6] = ["a", "é", "→ next\n", "👩‍👩‍👧", "word ", "e\u{301}"];

/// A generator of the same numbers in every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        usize::try_from(self.0 >> 33).unwrap() % sides
    }
}

fn put(key: &str, entry: EntryKind) -> Update {
    Update::Put {
        lane: Lane::Main,
        key: Some(key.into()),
        at: SystemTime::UNIX_EPOCH,
        entry,
    }
}

fn answer(text: &str) -> EntryKind {
    EntryKind::AgentMessage(AgentMessage {
        markdown: text.into(),
        streaming: true,
    })
}

fn thought(text: &str) -> EntryKind {
    EntryKind::Thought(Thought {
        text: text.into(),
        duration: None,
        streaming: true,
    })
}

fn call(output: &str) -> EntryKind {
    let mut call = ToolCall::new("c", "Bash", ToolKind::Execute);
    call.status = ToolStatus::InProgress;
    call.output = Some(ToolOutput::Terminal {
        stdout: output.into(),
        stderr: String::new(),
        interrupted: false,
    });
    EntryKind::ToolCall(call)
}

fn item(id: &str, output: &str) -> BackgroundItem {
    BackgroundItem {
        id: id.into(),
        kind: BackgroundKind::Shell,
        label: "make".into(),
        status: TaskStatus::Running,
        started: None,
        ended: None,
        tool_call: None,
        parent: None,
        output: OutputTail {
            text: Some(output.into()),
            ..OutputTail::default()
        },
        is_backgrounded: true,
        ambient: false,
    }
}

fn append(key: &str, text: &str) -> Update {
    Update::Append {
        key: key.into(),
        text: text.into(),
    }
}

fn printed(key: &str, text: &str) -> Update {
    Update::Tool {
        key: key.into(),
        patch: ToolPatch {
            appended: Some(text.into()),
            ..ToolPatch::default()
        },
    }
}

fn logged(id: &str, text: &str) -> Update {
    Update::BackgroundItem(BackgroundPatch {
        id: id.into(),
        appended: Some(text.into()),
        ..BackgroundPatch::default()
    })
}

/// A thread with one of every text that grows, and a copy of it with what its server keeps.
fn streaming() -> (Thread, Thread, Held) {
    let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/work");
    thread.apply_all(vec![
        put("answer", answer("é")),
        put("thought", thought("ü")),
        put("call", call("$ ")),
        Update::Background(vec![item("b1", "log "), item("b2", "")]),
    ]);
    let (copy, held) = (thread.clone(), Held::whole(&thread));
    (thread, copy, held)
}

/// `patch` as it arrives in another process.
fn sent(patch: &ThreadPatch) -> ThreadPatch {
    serde_json::from_str(&serde_json::to_string(patch).unwrap()).unwrap()
}

fn assert_same(copy: &Thread, thread: &Thread, at: &str) {
    assert_eq!(copy.entries(&Lane::Main), thread.entries(&Lane::Main), "{at}");
    assert_eq!(copy.background, thread.background, "{at}");
}

#[test]
fn texts_that_grew_travel_as_what_came_after_and_the_copy_is_the_original() {
    let (mut thread, mut copy, mut held) = streaming();
    let mut changes = Vec::new();
    for piece in PIECES {
        changes.extend(thread.apply_all(vec![
            append("answer", piece),
            append("thought", piece),
            printed("call", piece),
            logged("b1", piece),
        ]));
    }
    let patch = thread.patch_onto(&mut held, &changes).unwrap();
    assert!(patch.entries.is_empty() && patch.background.is_none());
    let added = PIECES.concat();
    assert!(patch.grown.iter().all(|grown| grown.text == added && grown.from == 2));
    assert_eq!((patch.grown.len(), patch.tails.len()), (3, 1));
    assert!(copy.apply_patch(sent(&patch)));
    assert_same(&copy, &thread, "after coalesced pieces");
}

#[test]
fn a_piece_of_a_long_answer_costs_its_own_length() {
    let (mut thread, _, mut held) = streaming();
    let changes = thread.apply(append("answer", &"long text ".repeat(20_000)));
    thread.patch_onto(&mut held, &changes).unwrap();
    let changes = thread.apply(append("answer", "more"));
    let bytes = |patch: &ThreadPatch| serde_json::to_string(patch).unwrap().len();
    assert!(bytes(&thread.patch_onto(&mut held, &changes).unwrap()) < 1_000);
    let old = thread.patch(&changes).unwrap();
    assert!(
        bytes(&old) > 200_000,
        "without what the other side holds it is the whole entry"
    );
    let text = serde_json::to_string(&old).unwrap();
    assert!(!text.contains("\"grown\"") && !text.contains("\"tails\""));
}

#[test]
fn what_did_more_than_grow_travels_whole() {
    let finish = |text: Option<&str>| Update::Finish {
        key: "answer".into(),
        text: text.map(Into::into),
        at: SystemTime::UNIX_EPOCH,
    };
    let tool = |patch: ToolPatch| Update::Tool {
        key: "call".into(),
        patch,
    };
    let long = "0123456789".repeat(STREAMED_OUTPUT / 10 + 1);
    for (what, update) in [
        ("replaced", put("answer", answer("something else"))),
        ("shortened", put("answer", answer(""))),
        ("ended", finish(None)),
        ("ended with another text", finish(Some("é, all of it"))),
        ("cut from the start", printed("call", &long)),
        (
            "another field",
            tool(ToolPatch {
                title: Some("new title".into()),
                appended: Some("more".into()),
                ..ToolPatch::default()
            }),
        ),
        (
            "failed",
            tool(ToolPatch {
                status: Some(ToolStatus::Failed),
                elapsed: Some(Duration::from_secs(1)),
                ..ToolPatch::default()
            }),
        ),
    ] {
        let (mut thread, mut copy, mut held) = streaming();
        let changes = thread.apply(update);
        let patch = thread.patch_onto(&mut held, &changes).unwrap();
        assert_eq!((patch.entries.len(), patch.grown.len()), (1, 0), "{what}");
        assert!(copy.apply_patch(sent(&patch)), "{what}");
        assert_same(&copy, &thread, what);
    }
    for (what, update) in [
        ("another list", Update::Background(vec![item("b2", "")])),
        ("cut from the start", logged("b1", &long)),
    ] {
        let (mut thread, mut copy, mut held) = streaming();
        let changes = thread.apply(update);
        let patch = thread.patch_onto(&mut held, &changes).unwrap();
        assert!(patch.background.is_some() && patch.tails.is_empty(), "{what}");
        assert!(copy.apply_patch(sent(&patch)), "{what}");
        assert_same(&copy, &thread, what);
    }
}

#[test]
fn an_addition_to_a_text_the_copy_does_not_hold_changes_nothing() {
    for lost in [append("answer", "lost"), logged("b1", "lost")] {
        let (mut thread, mut copy, mut held) = streaming();
        let changes = thread.apply(lost);
        thread.patch_onto(&mut held, &changes).unwrap();
        let changes = thread.apply_all(vec![
            append("answer", "é"),
            append("thought", "é"),
            logged("b1", "é"),
            Update::Title("new".into()),
        ]);
        let patch = thread.patch_onto(&mut held, &changes).unwrap();
        let before = copy.clone();
        assert!(!copy.apply_patch(sent(&patch)), "a batch between was lost");
        assert_same(&copy, &before, "nothing was laid");
        assert_eq!(copy.title, before.title);
        assert!(!Thread::new(ThreadId::from("t1"), "claude", "/work").apply_patch(sent(&patch)));
    }
}

#[test]
fn after_a_clearing_or_with_nothing_held_entries_travel_whole() {
    let (mut thread, _, mut held) = streaming();
    let mut changes = thread.apply(Update::Clear);
    changes.extend(thread.apply(put("answer", answer("é"))));
    assert!(thread.patch_onto(&mut held, &changes).is_none());
    let mut copy = thread.clone();
    let changes = thread.apply(append("answer", "→"));
    let mut nothing = Held::default();
    assert_eq!(thread.patch_onto(&mut nothing, &changes).unwrap().entries.len(), 1);
    let patch = thread.patch_onto(&mut held, &changes).unwrap();
    assert_eq!(patch.grown.len(), 1, "the whole thread is what the copy holds");
    assert!(copy.apply_patch(sent(&patch)));
    assert_same(&copy, &thread, "after the clearing");
}

#[test]
fn what_is_held_goes_with_the_entry() {
    let (mut thread, _, mut held) = streaming();
    assert_eq!(held.entries.len(), 3);
    let mut changes = thread.apply(Update::Remove { key: "thought".into() });
    changes.extend(thread.apply(Update::Finish {
        key: "answer".into(),
        text: None,
        at: SystemTime::UNIX_EPOCH,
    }));
    thread.patch_onto(&mut held, &changes).unwrap();
    assert_eq!(held.entries.len(), 1, "only the running call may still grow");
}

/// One of the things agents do to the texts with the keys `k0` to `k7` and the items `b0` to `b2`.
fn some_update(dice: &mut Dice) -> Update {
    let key = format!("k{}", dice.roll(8));
    let id = format!("b{}", dice.roll(3));
    let piece = PIECES[dice.roll(PIECES.len())].repeat(dice.roll(4));
    match dice.roll(16) {
        0 => put(&key, answer(&piece)),
        1 => put(&key, thought(&piece)),
        2 => put(&key, call(&piece)),
        3..=6 => append(&key, &piece),
        7..=9 => printed(&key, &piece),
        10 if dice.roll(8) == 0 => logged(&id, &"→ much ".repeat(STREAMED_OUTPUT / 9 + 1)),
        10..=12 => logged(&id, &piece),
        13 => Update::Finish {
            key,
            text: (dice.roll(2) == 0).then_some(piece),
            at: SystemTime::UNIX_EPOCH,
        },
        14 => Update::Background((0..dice.roll(4)).map(|n| item(&format!("b{n}"), &piece)).collect()),
        _ if dice.roll(6) == 0 => Update::Clear,
        _ => Update::Remove { key },
    }
}

#[test]
fn copies_fed_by_additions_stay_the_original_however_many_updates_a_patch_carries() {
    let mut dice = Dice(5);
    let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/work");
    let mut copies: Vec<(Thread, Held, Vec<Change>)> = (0..3)
        .map(|_| (thread.clone(), Held::whole(&thread), Vec::new()))
        .collect();
    let mut additions = 0;
    for step in 0..4_000 {
        let changes = thread.apply(some_update(&mut dice));
        for (copy, held, waiting) in &mut copies {
            waiting.extend(changes.iter().cloned());
            if dice.roll(3) > 0 {
                continue;
            }
            match thread.patch_onto(held, waiting) {
                Some(patch) => {
                    additions += patch.grown.len() + patch.tails.len();
                    assert!(copy.apply_patch(sent(&patch)), "step {step}");
                }
                None => *copy = thread.clone(),
            }
            waiting.clear();
            assert_same(copy, &thread, &format!("step {step}"));
        }
    }
    assert!(
        additions > 100,
        "only {additions} additions: the updates no longer test them"
    );
}
