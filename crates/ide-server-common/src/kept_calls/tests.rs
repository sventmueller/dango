use std::os::unix::fs::PermissionsExt;

use serde::{Deserialize, Serialize};

use super::*;

/// A call that carries some text and runs until it has an end.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Call {
    key: String,
    text: String,
    ended: bool,
}

impl Record for Call {
    fn key(&self) -> &str {
        &self.key
    }
}

impl Entry for Call {
    type Kept = Call;
    const WHAT: &'static str = "the calls of a test";
    const LIFETIME_MS: f64 = 100.0;
    const UNSURE_MS: f64 = 100.0;
    const ROOM: Room = Room {
        calls: 4096,
        bytes: 16 << 20,
    };
    const RESERVED: Room = Room { calls: 1, bytes: 10 };

    fn at(&self) -> f64 {
        0.0
    }
    fn weight(&self) -> usize {
        self.text.len()
    }
    fn kept(&self, _: &str) -> Option<Call> {
        Some(self.clone())
    }
    fn after_restart(kept: Call) -> Option<Call> {
        Some(kept)
    }
}

fn call(key: &str, text: &str) -> Call {
    Call {
        key: key.to_owned(),
        text: text.to_owned(),
        ended: false,
    }
}

fn take(calls: &Calls<Call>, key: &str, text: &str) -> io::Result<()> {
    calls.take(calls.lock(), key, call(key, text), false)
}

fn end(calls: &Calls<Call>, key: &str) {
    let mut table = calls.lock();
    table.taken.get_mut(key).unwrap().ended = true;
    calls.change(table, key);
}

/// What a server that starts now finds in `file`, by key, with whether it ended.
fn found(file: &Path) -> Vec<(String, bool)> {
    let Loaded::Known { held, unsure: None } = journal::load::<Call>(file, 0.0, 100.0) else {
        panic!("the file reads");
    };
    let mut held: Vec<_> = held.into_iter().map(|call| (call.key, call.ended)).collect();
    held.sort();
    held
}

fn settled(calls: &Calls<Call>) {
    while calls.shared.waiting().writing {
        std::thread::yield_now();
    }
}

#[test]
fn a_call_costs_a_line_of_the_log_and_the_file_takes_it_in_at_the_end() {
    let scratch = ide_core::testing::Scratch::new("kept-calls");
    let file = scratch.path().join("calls.json");
    let [_, log] = journal::logs_of(&file);
    let calls = Calls::default();
    calls.keep_in(file.clone(), 0.0);
    take(&calls, "a", "words").unwrap();
    take(&calls, "b", "words").unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"[]", "the table is not written again");
    assert_eq!(found(&file), [("a".into(), false), ("b".into(), false)]);
    end(&calls, "a");
    settled(&calls);
    assert_eq!(found(&file), [("a".into(), true), ("b".into(), false)]);
    let mut table = calls.lock();
    table.taken.remove("a");
    calls.change(table, "a");
    take(&calls, "a", "again").unwrap();
    assert_eq!(
        found(&file),
        [("a".into(), false), ("b".into(), false)],
        "a change that waited goes before a call that comes after it"
    );
    calls.flush();
    assert!(!log.exists());
    let held: Vec<Call> = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(held.len(), 2, "an older version reads all of it");
}

#[test]
fn a_log_that_outgrew_the_table_is_taken_in_while_calls_go_on() {
    let scratch = ide_core::testing::Scratch::new("kept-calls-outgrown");
    let file = scratch.path().join("calls.json");
    let [_, log] = journal::logs_of(&file);
    let calls = Calls::default();
    calls.keep_in(file.clone(), 0.0);
    let text = "x".repeat(LOG_BYTES / 8);
    for n in 0..30 {
        let key = format!("c-{n:02}");
        take(&calls, &key, &text).unwrap();
        end(&calls, &key);
    }
    settled(&calls);
    let logged = std::fs::metadata(&log).map_or(0, |log| log.len());
    assert!(std::fs::metadata(&file).unwrap().len() > logged, "{logged}");
    let all: Vec<_> = (0..30).map(|n| (format!("c-{n:02}"), true)).collect();
    assert_eq!(found(&file), all);
    drop(calls);
    assert_eq!(found(&file), all);
}

#[test]
fn a_log_left_from_a_crash_while_it_was_taken_in_counts() {
    let scratch = ide_core::testing::Scratch::new("kept-calls-crash");
    let file = scratch.path().join("calls.json");
    let [old, log] = journal::logs_of(&file);
    let calls = Calls::default();
    calls.keep_in(file.clone(), 0.0);
    take(&calls, "a", "words").unwrap();
    std::fs::rename(&log, &old).unwrap();
    take(&calls, "b", "words").unwrap();
    assert_eq!(found(&file), [("a".into(), false), ("b".into(), false)]);
    let after = Calls::<Call>::default();
    after.keep_in(file.clone(), 0.0);
    assert_eq!(after.lock().taken.len(), 2);
    assert!(!old.exists() && !log.exists(), "the file holds both now");
}

#[test]
fn a_call_the_disk_does_not_take_is_not_taken_and_the_next_one_writes_the_whole_table() {
    let scratch = ide_core::testing::Scratch::new("kept-calls-refused");
    let file = scratch.path().join("calls.json");
    let [_, log] = journal::logs_of(&file);
    let calls = Calls::default();
    calls.keep_in(file.clone(), 0.0);
    take(&calls, "a", "words").unwrap();
    std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o400)).unwrap();
    assert!(take(&calls, "b", "words").is_err());
    assert!(!calls.lock().taken.contains_key("b"));
    take(&calls, "c", "words").unwrap();
    assert!(!log.exists(), "nothing follows what may be half a line");
    assert_eq!(found(&file), [("a".into(), false), ("c".into(), false)]);
}

#[test]
fn a_file_that_cannot_be_read_is_not_written_over_and_taken_in_once_it_can() {
    let scratch = ide_core::testing::Scratch::new("kept-calls-blind");
    let file = scratch.path().join("calls.json");
    std::fs::create_dir(&file).unwrap();
    let calls = Calls::default();
    calls.keep_in(file.clone(), 0.0);
    let mut table = calls.lock();
    assert!(!calls.is_known(&mut table, 0.0));
    calls.take(table, "stop", call("stop", ""), true).unwrap();
    end(&calls, "stop");
    calls.flush();
    assert!(file.is_dir());
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(&file, serde_json::to_vec(&[call("before", "")]).unwrap()).unwrap();
    let mut table = calls.lock();
    assert!(calls.is_known(&mut table, 0.0));
    calls.take(table, "new", call("new", ""), false).unwrap();
    let all = [("before".into(), false), ("new".into(), false), ("stop".into(), true)];
    assert_eq!(found(&file), all);
}

#[test]
fn a_full_table_has_room_for_an_urgent_call_alone() {
    let calls = Calls::default();
    let mut table = calls.lock();
    let whole = "x".repeat(Call::ROOM.bytes);
    table.taken.insert("whole".into(), call("whole", &whole));
    assert!(!table.has_room(&call("a", "x"), false));
    assert!(table.has_room(&call("a", "x"), true));
    assert!(!table.has_room(&call("a", "more than ten"), true));
    table.expire(101.0);
    assert!(table.taken.is_empty());
}
