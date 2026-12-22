use std::time::SystemTime;

use super::*;
use crate::model::{AgentMessage, BackgroundKind, EntryKind, OutputTail, TaskStatus};
use crate::update::{SubagentPatch, Update};

/// A generator of the same numbers in every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        usize::try_from(self.0 >> 33).unwrap() % sides
    }
}

fn message(text: &str) -> EntryKind {
    EntryKind::AgentMessage(AgentMessage {
        markdown: text.into(),
        streaming: true,
    })
}

fn put(lane: Lane, key: Option<String>, text: &str) -> Update {
    Update::Put {
        lane,
        key,
        at: SystemTime::UNIX_EPOCH,
        entry: message(text),
    }
}

fn background(id: usize) -> BackgroundItem {
    BackgroundItem {
        id: format!("b{id}"),
        kind: BackgroundKind::Shell,
        label: "make".into(),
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

fn some_lane(dice: &mut Dice) -> Lane {
    match dice.roll(4) {
        0 => Lane::Subagent("helper".into()),
        1 => Lane::Subagent("scout".into()),
        _ => Lane::Main,
    }
}

/// One of the changes an agent makes, on the keys `k0` to `k59`.
fn update(dice: &mut Dice, step: usize) -> Update {
    let key = format!("k{}", dice.roll(60));
    match dice.roll(12) {
        0..=3 => put(some_lane(dice), Some(key), "new"),
        4 => put(some_lane(dice), None, "without a key"),
        5..=7 => Update::Append {
            key,
            text: format!(" {step}"),
        },
        8 | 9 => Update::Remove { key },
        10 => Update::Subagent(SubagentPatch::new("scout", SystemTime::UNIX_EPOCH)),
        _ => Update::Background((0..dice.roll(4)).map(background).collect()),
    }
}

/// That the lookups of `copy` are those a repair builds from its timelines.
fn assert_repaired(copy: &Thread, step: usize) {
    let mut repaired = copy.clone();
    repaired.repair();
    assert_eq!(copy.places, repaired.places, "places after step {step}");
    assert_eq!(copy.keys, repaired.keys, "keys after step {step}");
    assert_eq!(copy.next, repaired.next, "the next id after step {step}");
}

fn assert_same_timelines(copy: &Thread, thread: &Thread, step: usize) {
    for lane in [
        Lane::Main,
        Lane::Subagent("helper".into()),
        Lane::Subagent("scout".into()),
    ] {
        assert_eq!(copy.entries(&lane), thread.entries(&lane), "{lane:?} after step {step}");
    }
}

/// A thread with `count` entries in the main timeline, keyed `k0` on, and one in a subagent's.
fn long(count: usize) -> Thread {
    let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/work");
    for index in 0..count {
        thread.apply(put(Lane::Main, Some(format!("k{index}")), "text"));
    }
    thread.apply(put(Lane::Subagent("helper".into()), Some("aside".into()), "aside"));
    thread
}

fn ids(thread: &Thread, lane: &Lane) -> Vec<EntryId> {
    thread.entries(lane).iter().map(|entry| entry.id).collect()
}

#[test]
fn a_patched_copy_has_the_indexes_a_repair_would_build() {
    let mut dice = Dice(7);
    let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/work");
    let mut copy = thread.clone();
    for step in 0..2_000 {
        let updates: Vec<Update> = (0..=dice.roll(4)).map(|_| update(&mut dice, step)).collect();
        let changes = thread.apply_all(updates);
        let patch = thread.patch(&changes).expect("nothing is cleared");
        assert!(copy.apply_patch(patch.clone()));
        assert_repaired(&copy, step);
        assert_same_timelines(&copy, &thread, step);
        if dice.roll(5) == 0 {
            assert!(copy.apply_patch(patch));
            assert_repaired(&copy, step);
            assert_same_timelines(&copy, &thread, step);
        }
    }
    assert_eq!(copy.keys, thread.keys);
    assert_eq!(copy.places, thread.places);
}

/// A patch that puts `lane` of `copy` in some other order, without some of its entries and with some new ones.
fn shuffled(copy: &Thread, lane: &Lane, dice: &mut Dice) -> ThreadPatch {
    let mut patch = copy.patch(&[]).expect("nothing is cleared");
    let mut order = ids(copy, lane);
    for _ in 0..dice.roll(4) {
        if !order.is_empty() {
            let (from, to) = (dice.roll(order.len()), dice.roll(order.len()));
            order.swap(from, to);
        }
    }
    if dice.roll(3) == 0 {
        order.truncate(dice.roll(order.len() + 1));
    }
    for offset in 0..dice.roll(3) {
        let id = EntryId(copy.next + u64::try_from(offset).unwrap());
        patch.entries.push(Entry {
            id,
            at: SystemTime::UNIX_EPOCH,
            kind: message("from the server"),
            uuid: None,
            follows: None,
            key: Some(format!("n{}", id.0)),
        });
        order.insert(dice.roll(order.len() + 1), id);
    }
    patch.order = vec![(lane.clone(), order)];
    patch
}

#[test]
fn a_patch_in_any_order_leaves_the_indexes_a_repair_would_build() {
    let mut dice = Dice(11);
    let mut copy = long(40);
    for step in 0..500 {
        let lane = some_lane(&mut dice);
        let patch = shuffled(&copy, &lane, &mut dice);
        let order = patch.order[0].1.clone();
        assert!(copy.apply_patch(patch));
        assert_eq!(ids(&copy, &lane), order, "the order of step {step}");
        assert_repaired(&copy, step);
    }
}

#[test]
fn an_entry_no_timeline_has_is_dropped_with_its_key() {
    let mut copy = long(3);
    let mut patch = copy.patch(&[]).expect("nothing is cleared");
    patch.entries.push(Entry {
        id: EntryId(900),
        at: SystemTime::UNIX_EPOCH,
        kind: message("in no timeline"),
        uuid: None,
        follows: None,
        key: Some("ghost".into()),
    });
    assert!(copy.apply_patch(patch));
    assert!(!copy.keys.contains_key("ghost"));
    assert_repaired(&copy, 0);
}

#[test]
fn a_streamed_piece_of_text_shares_the_indexes_with_the_snapshots_before_it() {
    let mut thread = long(300);
    let mut copy = thread.clone();
    let shown = copy.clone();
    let changes = thread.apply(Update::Append {
        key: "k299".into(),
        text: " more".into(),
    });
    assert!(copy.apply_patch(thread.patch(&changes).expect("nothing is cleared")));
    assert!(
        Arc::ptr_eq(&copy.places, &shown.places),
        "the places are neither copied nor built"
    );
    assert!(Arc::ptr_eq(&copy.keys, &shown.keys));
    assert_eq!(copy.entry_by_key("k299"), thread.entry_by_key("k299"));
    let untouched = copy.main.iter().zip(&shown.main).filter(|(a, b)| Arc::ptr_eq(a, b));
    assert_eq!(untouched.count(), 299, "the other entries are the same ones");
}

#[test]
fn a_change_in_one_lane_leaves_the_others_where_they_are() {
    let mut thread = long(50);
    let mut copy = thread.clone();
    let main = copy.main.as_ptr();
    let changes = thread.apply(put(Lane::Subagent("helper".into()), Some("next".into()), "next"));
    assert!(copy.apply_patch(thread.patch(&changes).expect("nothing is cleared")));
    assert_eq!(copy.main.as_ptr(), main);
    assert_eq!(copy.places, thread.places);
    assert_repaired(&copy, 0);
}

#[test]
fn a_copy_of_a_thread_shares_the_lists_beside_its_timelines() {
    let mut thread = long(2);
    thread.apply(Update::Background(vec![background(1)]));
    let copy = thread.clone();
    assert!(Arc::ptr_eq(&copy.background, &thread.background));
    assert!(Arc::ptr_eq(&copy.subagents, &thread.subagents));
    assert!(Arc::ptr_eq(&copy.usage, &thread.usage));
    assert!(Arc::ptr_eq(&copy.todos, &thread.todos));
    assert!(Arc::ptr_eq(&copy.rate_limits, &thread.rate_limits));
}
