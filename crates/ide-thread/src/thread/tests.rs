use std::time::SystemTime;

use super::*;
use crate::{AgentMessage, ThreadId};

fn put(thread: &mut Thread, lane: Lane, key: &str) -> EntryId {
    let entry = EntryKind::AgentMessage(AgentMessage {
        markdown: key.into(),
        streaming: false,
    });
    let update = Update::Put {
        lane,
        key: Some(key.into()),
        at: SystemTime::now(),
        entry,
    };
    match thread.apply(update)[..] {
        [.., Change::Inserted { id, .. }] => id,
        _ => panic!("{key} was not inserted"),
    }
}

#[test]
fn a_repair_rebuilds_the_indexes_a_change_left_halfway() {
    let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/work");
    put(&mut thread, Lane::Main, "first");
    let second = put(&mut thread, Lane::Main, "second");
    let aside = put(&mut thread, Lane::Subagent("helper".into()), "aside");
    thread.main.remove(0);
    thread.next = 1;
    thread.running = 3;

    thread.repair();

    assert_eq!(thread.place(second), Some((&Lane::Main, 0)));
    assert_eq!(thread.entry_by_key("second").map(|e| e.id), Some(second));
    assert!(
        thread.entry_by_key("first").is_none(),
        "a key of a removed entry is dropped"
    );
    assert_eq!(thread.place(aside), Some((&Lane::Subagent("helper".into()), 0)));
    assert_eq!(thread.running, 0);
    let later = put(&mut thread, Lane::Main, "later");
    assert!(later.0 > aside.0, "new entries take numbers no entry has");
}
