//! What a delta costs while the app still shows the thread as it was before it: the session's copy of the thread
//! shares the outputs and answers in it, so a delta copies what it adds and not what is there.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::UNIX_EPOCH;

use ide_thread::{
    AgentMessage, BackgroundItem, BackgroundKind, BackgroundPatch, EntryKind, Lane, OutputTail, TaskStatus, Thread,
    ThreadId, ToolCall, ToolKind, ToolPatch, ToolStatus, ToolView, Update,
};

struct Counting;

static ALLOCATED: AtomicUsize = AtomicUsize::new(0);

// SAFETY: Every call is passed on to the system allocator unchanged; only the bytes handed out are added up.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATED.fetch_add(layout.size(), Ordering::Relaxed);
        // SAFETY: The caller's guarantees for `layout` hold for the system allocator too.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: `block` came from `alloc` or `realloc` above, which handed out the system allocator's blocks.
        unsafe { System.dealloc(block, layout) };
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        ALLOCATED.fetch_add(size, Ordering::Relaxed);
        // SAFETY: As for `dealloc`; the caller vouches for `size`.
        unsafe { System.realloc(block, layout, size) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// How many bytes `work` had allocated.
fn allocated(work: impl FnOnce()) -> usize {
    let before = ALLOCATED.load(Ordering::Relaxed);
    work();
    ALLOCATED.load(Ordering::Relaxed) - before
}

fn command(id: usize) -> BackgroundItem {
    BackgroundItem {
        id: format!("b{id}"),
        kind: BackgroundKind::Shell,
        label: "cargo build".into(),
        status: TaskStatus::Running,
        started: None,
        ended: None,
        tool_call: None,
        parent: None,
        output: OutputTail::default(),
        is_backgrounded: true,
        ambient: false,
    }
}

fn output_of(id: usize, text: &str) -> Update {
    Update::BackgroundItem(BackgroundPatch {
        id: format!("b{id}"),
        appended: Some(text.into()),
        ..BackgroundPatch::default()
    })
}

fn card_output(text: &str) -> Update {
    Update::Tool {
        key: "cmd".into(),
        patch: ToolPatch {
            appended: Some(text.into()),
            ..ToolPatch::default()
        },
    }
}

fn answer(text: &str) -> Update {
    Update::Append {
        key: "answer".into(),
        text: text.into(),
    }
}

/// Five commands in the background and one on a card with half a megabyte of output each, and a two-megabyte answer.
fn busy() -> Thread {
    let mut thread = Thread::new(ThreadId::from("t"), "codex", "/work");
    thread.apply(Update::Background((0..5).map(command).collect()));
    let mut call = ToolCall::new("cmd", "Bash", ToolKind::Execute);
    call.status = ToolStatus::InProgress;
    call.view = ToolView::Command {
        command: "cargo test".into(),
        description: None,
        background: false,
        timeout: None,
    };
    for (key, entry) in [
        ("cmd", EntryKind::ToolCall(call)),
        ("answer", EntryKind::AgentMessage(AgentMessage::default())),
    ] {
        thread.apply(Update::Put {
            lane: Lane::Main,
            key: Some(key.into()),
            at: UNIX_EPOCH,
            entry,
        });
    }
    let chunk = "x".repeat(4096);
    for _ in 0..128 {
        for id in 0..5 {
            thread.apply(output_of(id, &chunk));
        }
        thread.apply(card_output(&chunk));
        thread.apply(answer(&chunk));
        thread.apply(answer(&chunk));
        thread.apply(answer(&chunk));
        thread.apply(answer(&chunk));
    }
    thread
}

#[test]
fn a_delta_copies_what_it_adds_while_the_thread_before_it_is_shown() {
    let mut session = Arc::new(busy());
    let delta = "y".repeat(100);
    let updates: Vec<Update> = (0..100)
        .flat_map(|n| [output_of(n % 5, &delta), card_output(&delta), answer(&delta)])
        .collect();
    let deltas = updates.len();
    let mut copied = 0;
    for update in updates {
        let shown = Arc::clone(&session);
        copied += allocated(|| {
            Arc::make_mut(&mut session).apply(update);
        });
        drop(shown);
    }
    assert!(
        copied < deltas * 16 * 1024,
        "{} KiB copied for {deltas} deltas of 100 bytes",
        copied / 1024
    );
    let thread = &session;
    assert!(thread.background()[0].output.text.as_deref().unwrap().ends_with(&delta));
    let Some(EntryKind::AgentMessage(message)) = thread.entry_by_key("answer").map(|entry| &entry.kind) else {
        panic!("the answer");
    };
    assert_eq!(message.markdown.len(), 4 * 128 * 4096 + 100 * 100);
}
