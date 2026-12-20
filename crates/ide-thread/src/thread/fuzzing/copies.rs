//! A thread and its copy in another process, changed, sent and received in the order the fuzzer's bytes choose: the copy
//! is the original once nothing waits, or says that it missed something and takes the whole; it never differs silently.

use std::collections::VecDeque;
use std::time::SystemTime;

use super::assert_copy;
use crate::model::{
    AgentMessage, BackgroundItem, BackgroundKind, EntryKind, Lane, OutputTail, Status, TaskStatus, Thought, ThreadId,
    ToolCall, ToolKind, ToolOutput, ToolStatus,
};
use crate::thread::{Held, Thread, ThreadPatch};
use crate::update::{BackgroundPatch, Change, SubagentPatch, ToolPatch, Update};

/// The steps one input takes at most.
const STEPS: usize = 400;
const KEYS: [&str; 5] = ["a", "b", "c", "d", "e"];
const ITEMS: [&str; 3] = ["i", "j", "k"];
const TEXTS: [&str; 8] = ["", "a", "é", "→ next\n", "👩‍👩‍👧", "word ", "e\u{301}", "\n\n"];

/// Takes a step for every three bytes of `bytes`, then delivers what still waits.
pub fn copies(bytes: &[u8]) {
    let mut pair = Pair::new();
    for [what, which, text] in bytes.as_chunks::<3>().0.iter().take(STEPS) {
        pair.step(*what, *which, *text);
    }
    pair.settle();
}

/// What is on its way to the copy, as the server sent it.
enum Sent {
    Patch(String),
    Whole(Box<Thread>),
}

struct Pair {
    thread: Thread,
    copy: Thread,
    held: Held,
    changes: Vec<Change>,
    wire: VecDeque<Sent>,
}

impl Pair {
    fn new() -> Pair {
        let thread = Thread::new(ThreadId::from("t1"), "claude", "/work");
        Pair {
            copy: thread.clone(),
            held: Held::whole(&thread),
            thread,
            changes: Vec::new(),
            wire: VecDeque::new(),
        }
    }

    fn step(&mut self, what: u8, which: u8, text: u8) {
        match what % 20 {
            0..=2 => self.send(),
            3..=5 => self.deliver(),
            6 => self.take_whole(),
            _ => {
                let update = update(what, usize::from(which), usize::from(text));
                for change in self.thread.apply(update) {
                    if !self.changes.contains(&change) {
                        self.changes.push(change);
                    }
                }
            }
        }
    }

    /// The copy asks for the whole thread: the feed counts on from it, and the mirror refuses by their revision the
    /// patches that were on their way.
    fn take_whole(&mut self) {
        self.copy = self.thread.clone();
        self.held = Held::whole(&self.thread);
        self.changes.clear();
        self.wire.clear();
    }

    /// Sends what changed since the last time.
    fn send(&mut self) {
        let changes = std::mem::take(&mut self.changes);
        if changes.is_empty() {
            return;
        }
        let sent = match self.thread.patch_onto(&mut self.held, &changes) {
            Some(patch) => Sent::Patch(serde_json::to_string(&patch).unwrap_or_default()),
            None => Sent::Whole(Box::new(self.thread.clone())),
        };
        self.wire.push_back(sent);
    }

    /// The copy takes the oldest thing on its way, and the whole thread where it finds that it missed something.
    fn deliver(&mut self) {
        match self.wire.pop_front() {
            None => return,
            Some(Sent::Whole(thread)) => self.copy = *thread,
            Some(Sent::Patch(json)) => {
                let patch: ThreadPatch =
                    serde_json::from_str(&json).unwrap_or_else(|error| panic!("{error} in a patch: {json}"));
                if !self.copy.apply_patch(patch) {
                    self.take_whole();
                }
            }
        }
        if self.wire.is_empty() && self.changes.is_empty() {
            assert_copy(&self.copy, &self.thread);
            assert_head(&self.copy, &self.thread);
        }
    }

    fn settle(&mut self) {
        self.send();
        while !self.wire.is_empty() {
            self.deliver();
        }
        assert_copy(&self.copy, &self.thread);
        assert_head(&self.copy, &self.thread);
    }
}

fn assert_head(copy: &Thread, thread: &Thread) {
    assert_eq!(copy.title, thread.title);
    assert_eq!(copy.status, thread.status);
    assert_eq!(copy.session, thread.session);
    assert_eq!(copy.subagents, thread.subagents);
}

fn pick(from: &[&str], at: usize) -> String {
    from[at % from.len()].to_owned()
}

fn update(what: u8, which: usize, text: usize) -> Update {
    let key = pick(&KEYS, which);
    let lane = match which / KEYS.len() % 3 {
        0 => Lane::Main,
        owner => Lane::Subagent(format!("s{owner}")),
    };
    let words = pick(&TEXTS, text);
    let put = |entry| Update::Put {
        lane,
        key: Some(key.clone()),
        at: SystemTime::UNIX_EPOCH,
        entry,
    };
    match what % 20 {
        7 => put(EntryKind::AgentMessage(AgentMessage {
            markdown: words.as_str().into(),
            streaming: !which.is_multiple_of(2),
        })),
        8 => put(EntryKind::Thought(Thought {
            text: words.as_str().into(),
            duration: None,
            streaming: true,
        })),
        9 => put(call(&words)),
        10..=12 => Update::Append { key, text: words },
        13 => Update::Tool {
            key,
            patch: ToolPatch {
                appended: Some(words),
                status: which.is_multiple_of(11).then_some(ToolStatus::Completed),
                ..ToolPatch::default()
            },
        },
        14 => Update::BackgroundItem(BackgroundPatch {
            id: pick(&ITEMS, which),
            appended: Some(words),
            status: which.is_multiple_of(7).then_some(TaskStatus::Completed),
            ..BackgroundPatch::default()
        }),
        15 => Update::Background(
            (ITEMS.iter().enumerate())
                .filter(|(at, _)| which >> at & 1 == 1)
                .map(|(_, id)| item(id, &words))
                .collect(),
        ),
        16 => Update::Finish {
            key,
            text: which.is_multiple_of(3).then_some(words),
            at: SystemTime::UNIX_EPOCH,
        },
        17 => Update::Remove { key },
        18 if which.is_multiple_of(16) => Update::Clear,
        18 => Update::Subagent(SubagentPatch::new(format!("s{}", which % 3), SystemTime::UNIX_EPOCH)),
        _ if which.is_multiple_of(2) => Update::Status(Status::Running),
        _ => Update::Title(words),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A generator of the same numbers in every run.
    fn dice(seed: u64) -> impl FnMut() -> u8 {
        let mut state = seed;
        move || {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            state.to_be_bytes()[2]
        }
    }

    #[test]
    fn a_text_that_comes_back_after_the_whole_thread_was_taken_reaches_the_copy() {
        copies(&[7, 1, 1, 0, 0, 0, 3, 0, 0, 7, 1, 2, 6, 0, 0, 7, 1, 1]);
    }

    #[test]
    fn a_copy_never_differs_silently_whatever_order_things_come_in() {
        for seed in 0..200 {
            let mut roll = dice(seed);
            let bytes: Vec<u8> = (0..600).map(|_| roll()).collect();
            copies(&bytes);
        }
    }
}
