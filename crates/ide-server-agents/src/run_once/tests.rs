use std::collections::HashMap;

use super::*;

fn answer_of<T: serde::Serialize>(value: &T) -> Reply {
    Reply::Answer(ide_wire::Content::of(value).ok())
}

#[test]
fn a_look_at_a_call_tells_how_it_stands_without_taking_it() {
    let once = Once::default();
    assert_eq!(once.look("k", 0.0, Clock::UNKNOWN), None, "never heard of (E469)");
    assert_eq!(
        once.begin("k", 0.0, Clock::UNKNOWN, None),
        Begun::New,
        "the look did not take it"
    );
    assert_eq!(once.look("k", 0.0, Clock::UNKNOWN), Some(Begun::Running));
    once.end("k", &Reply::Done);
    assert_eq!(
        once.look("k", 0.0, Clock::UNKNOWN),
        Some(Begun::Ended(Box::new(Reply::Done)))
    );
    assert_eq!(
        once.look("k", LIFETIME_MS + 1.0, Clock::UNKNOWN),
        None,
        "forgotten after its time"
    );
}

#[test]
fn a_call_runs_once_and_a_repeat_hears_how_it_stands() {
    let once = Once::default();
    assert_eq!(once.begin("c-1", 0.0, Clock::UNKNOWN, None), Begun::New);
    assert_eq!(once.begin("c-1", 1.0, Clock::UNKNOWN, None), Begun::Running);
    once.end("c-1", &Reply::Done);
    assert_eq!(
        once.begin("c-1", 2.0, Clock::UNKNOWN, None),
        Begun::Ended(Box::new(Reply::Done))
    );
    once.drop_it("c-1");
    assert_eq!(
        once.begin("c-1", 3.0, Clock::UNKNOWN, None),
        Begun::New,
        "a call that did not run may come again"
    );
    assert_eq!(
        once.begin("c-1", 4.0 + LIFETIME_MS, Clock::UNKNOWN, None),
        Begun::New,
        "an expired id is forgotten"
    );
}

#[test]
fn a_full_table_refuses_a_new_call_rather_than_forget_one_in_its_lifetime() {
    let once = Once::default();
    assert_eq!(once.begin("running", 0.0, Clock::UNKNOWN, None), Begun::New);
    for n in 1..REMEMBERED {
        let key = format!("c-{n}");
        assert_eq!(once.begin(&key, n as f64, Clock::UNKNOWN, None), Begun::New);
        once.end(&key, &Reply::Done);
    }
    assert_eq!(
        once.begin("new", 1e6, Clock::UNKNOWN, None),
        Begun::Refused(full()),
        "not run, may come again"
    );
    assert_eq!(
        once.begin("c-1", 1e6, Clock::UNKNOWN, None),
        Begun::Ended(Box::new(Reply::Done)),
        "no id is forgotten early"
    );
    assert_eq!(once.begin("running", 1e6, Clock::UNKNOWN, None), Begun::Running);
    assert_eq!(
        once.begin("new", 1.0 + LIFETIME_MS, Clock::UNKNOWN, None),
        Begun::New,
        "room once ids expired"
    );
}

#[test]
fn a_restart_answers_what_ended_as_it_did_and_what_ran_as_unclear() {
    let scratch = ide_core::testing::Scratch::new("server-session-once");
    let file = scratch.path().join("server-session-commands.json");
    let before = Once::default();
    before.keep_in(file.clone(), 0.0);
    assert_eq!(before.begin("running", 0.0, Clock::UNKNOWN, None), Begun::New);
    assert_eq!(before.begin("done", 0.0, Clock::UNKNOWN, None), Begun::New);
    before.end("done", &answer_of(&1));
    before.flush();

    let after = Once::default();
    after.keep_in(file.clone(), 10.0);
    assert_eq!(
        after.begin("done", 10.0, Clock::UNKNOWN, None),
        Begun::Ended(Box::new(answer_of(&1)))
    );
    assert_eq!(
        after.begin("running", 10.0, Clock::UNKNOWN, None),
        Begun::Ended(Box::new(unclear(STOPPED)))
    );

    std::fs::write(&file, b"{damaged").unwrap();
    let damaged = Once::default();
    damaged.keep_in(file.clone(), 10.0);
    assert!(
        ide_core::atomic_write::bad_copy(&file).exists(),
        "a copy of what it held is kept"
    );
    let lost = Begun::Ended(Box::new(unclear(LOST)));
    assert_eq!(
        damaged.begin("done", 11.0, Clock::UNKNOWN, None),
        lost,
        "never run again as if it were new"
    );
    damaged.flush();
    let later = Once::default();
    later.keep_in(file, 12.0);
    assert_eq!(
        later.begin("running", 12.0, Clock::UNKNOWN, None),
        lost,
        "nor after the next restart"
    );
    assert_eq!(
        later.begin("running", 13.0 + LIFETIME_MS, Clock::UNKNOWN, None),
        Begun::New,
        "its ids expired"
    );
}

#[test]
fn a_file_of_1_0_48_is_read_and_written_as_replies_are_kept_now() {
    let scratch = ide_core::testing::Scratch::new("server-session-once-older");
    let file = scratch.path().join("calls.json");
    let held = serde_json::json!([
        {"key": "answered", "at": 0.0, "reply": {"reply": "answer", "with": "{\"a\":1}"}},
        {"key": "lost", "at": 0.0, "reply": {"reply": "unclear", "with": {"reason": LOST}}},
        {"key": "running", "at": 0.0, "reply": null},
    ]);
    std::fs::write(&file, held.to_string()).unwrap();
    let answer = answer_of(&serde_json::json!({"a": 1}));
    for read in ["as it was", "as it was written again"] {
        let once = Once::default();
        once.keep_in(file.clone(), 1.0);
        for (key, reply) in [
            ("answered", answer.clone()),
            ("lost", unclear(LOST)),
            ("running", unclear(STOPPED)),
        ] {
            let ended = Some(Begun::Ended(Box::new(reply)));
            assert_eq!(once.look(key, 1.0, Clock::UNKNOWN), ended, "{key} {read}");
        }
    }
}

#[test]
fn a_call_made_after_the_damage_is_new() {
    let scratch = ide_core::testing::Scratch::new("server-session-once-after-damage");
    let file = scratch.path().join("calls.json");
    std::fs::write(&file, b"{damaged").unwrap();
    let earlier = format!("session:prompt-{}", ide_thread::ThreadId::new());
    let made = made_at(&earlier).expect("the id says when it was made");
    assert!((made - ide_core::clock::now_ms_f64()).abs() < 60_000.0);
    let once = Once::default();
    once.keep_in(file, made + 1.0);
    assert!(matches!(
        once.begin(&earlier, made + 2.0, Clock::UNKNOWN, None),
        Begun::Ended(_)
    ));
    let digits = earlier["session:prompt-t".len()..].split('-').next().unwrap();
    let nanos = u64::from_str_radix(digits, 16).unwrap() + 5_000_000;
    let close = Clock::told(0, 0.0);
    assert_eq!(
        once.begin(&format!("start:start-t{nanos:x}-1-0"), made + 6.0, close, None),
        Begun::Ended(Box::new(unclear(LOST))),
        "too close to the damage to tell"
    );
    let nanos = nanos + 1_000_000 * 31_000;
    assert_eq!(
        once.begin(&format!("start:start-t{nanos:x}-1-0"), made + 31_006.0, close, None),
        Begun::New
    );
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "times since 1970 fit"
)]
fn whole(time: f64) -> u64 {
    time as u64
}

#[test]
fn a_damaged_file_tells_the_calls_by_the_server_s_clock_however_wrong_the_client_s_is() {
    const MINUTE: f64 = 60_000.0;
    let scratch = ide_core::testing::Scratch::new("server-session-once-clocks");
    let file = scratch.path().join("calls.json");
    std::fs::write(&file, b"{damaged").unwrap();
    let damage = ide_core::clock::now_ms_f64();
    let key = |theirs: f64| format!("session:prompt-t{:x}-1-0", whole(theirs * 1e6));
    // The client's clock is ahead by `ahead`, and it made the id at `made` by the server's.
    let began = |made: f64, ahead: f64, told: bool| {
        let once = Once::default();
        once.keep_in(file.clone(), damage);
        let now = made + 100.0;
        let clock = match told {
            true => Clock::told(whole(now + ahead), now),
            false => Clock::UNKNOWN,
        };
        let look = once.look(&key(made + ahead), now, clock);
        let begun = once.begin(&key(made + ahead), now, clock, None);
        assert_eq!(look.is_none(), begun == Begun::New, "a look tells the same");
        drop(once);
        let _ = std::fs::write(&file, b"{damaged");
        begun == Begun::New
    };
    for ahead in [-90.0 * MINUTE, -2.0 * MINUTE, 0.0, 2.0 * MINUTE, 90.0 * MINUTE] {
        assert!(!began(damage - MINUTE, ahead, true), "it may have run, {ahead}");
        assert!(began(damage + MINUTE, ahead, true), "it is new, {ahead}");
    }
    assert!(
        !began(damage - MINUTE, 5.0 * MINUTE, false),
        "a client may not tell its clock"
    );
    assert!(!began(damage - MINUTE, 90.0 * MINUTE, false), "nor that it is far off");
    assert!(began(damage + 11.0 * MINUTE, 0.0, false), "and is not held up for good");
}

#[test]
fn a_call_runs_only_once_its_id_is_on_the_disk_and_an_unreadable_file_is_not_written_over() {
    let scratch = ide_core::testing::Scratch::new("server-session-once-disk");
    let file = scratch.path().join("calls.json");
    std::fs::create_dir(&file).unwrap();
    let once = Once::default();
    once.keep_in(file.clone(), 0.0);
    assert_eq!(
        once.begin("c-1", 0.0, Clock::UNKNOWN, None),
        Begun::Refused(unkept()),
        "the kept ids are unknown"
    );
    assert!(file.is_dir(), "nothing was written over it");
    std::fs::remove_dir(&file).unwrap();
    let kept = [Entry::new("c-0", 0.0, None, Some(Reply::Done))];
    std::fs::write(&file, serde_json::to_vec(&kept).unwrap()).unwrap();
    assert_eq!(
        once.begin("c-0", 0.0, Clock::UNKNOWN, None),
        Begun::Ended(Box::new(Reply::Done)),
        "read before it is looked up"
    );
    assert_eq!(
        once.begin("c-1", 0.0, Clock::UNKNOWN, None),
        Begun::New,
        "taken once the file reads"
    );

    let locked = scratch.path().join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(0o500)).unwrap();
    let once = Once::default();
    once.keep_in(locked.join("calls.json"), 0.0);
    assert_eq!(
        once.begin("c-2", 0.0, Clock::UNKNOWN, None),
        Begun::Refused(unkept()),
        "not run without its id on the disk"
    );
    assert_eq!(
        once.begin("c-2", 0.0, Clock::UNKNOWN, None),
        Begun::Refused(unkept()),
        "and not counted as running"
    );
}

#[test]
fn a_large_answer_is_not_kept_and_crowds_out_no_call() {
    let once = Once::default();
    let large = answer_of(&"x".repeat(ONE_ANSWER));
    assert_eq!(once.begin("c-1", 0.0, Clock::UNKNOWN, None), Begun::New);
    once.end("c-1", &large);
    let ran = Begun::Ended(Box::new(unclear(TOO_LARGE)));
    assert_eq!(
        once.begin("c-1", 1.0, Clock::UNKNOWN, None),
        ran,
        "it does not run again"
    );
    let medium = answer_of(&"x".repeat(ONE_ANSWER / 2));
    for n in 0..40 {
        let key = format!("m-{n}");
        assert_eq!(once.begin(&key, 2.0, Clock::UNKNOWN, None), Begun::New);
        once.end(&key, &medium);
    }
    assert_eq!(
        once.look("m-0", 3.0, Clock::UNKNOWN),
        Some(Begun::Ended(Box::new(medium)))
    );
    assert_eq!(once.look("m-39", 3.0, Clock::UNKNOWN), Some(ran));
    assert_eq!(once.begin("small", 2.0, Clock::UNKNOWN, None), Begun::New);
    let started = Reply::Started { session: 7 };
    once.end("small", &started);
    assert_eq!(
        once.look("small", 3.0, Clock::UNKNOWN),
        Some(Begun::Ended(Box::new(started)))
    );
}

#[test]
fn what_stops_or_answers_runs_without_room_or_a_disk_and_still_once() {
    let once = Once::default();
    for n in 0..REMEMBERED {
        once.lock().taken.insert(
            format!("c-{n}"),
            Entry::new(&format!("c-{n}"), 0.0, None, Some(Reply::Done)),
        );
    }
    assert_eq!(once.begin("new", 1.0, Clock::UNKNOWN, None), Begun::Refused(full()));
    assert_eq!(once.begin_urgent("stop", 1.0, Clock::UNKNOWN, None), Begun::New);
    once.end("stop", &Reply::Done);
    let done = Begun::Ended(Box::new(Reply::Done));
    assert_eq!(once.begin_urgent("stop", 2.0, Clock::UNKNOWN, None), done);

    let scratch = ide_core::testing::Scratch::new("server-session-once-urgent");
    let file = scratch.path().join("calls.json");
    std::fs::create_dir(&file).unwrap();
    let blind = Once::default();
    blind.keep_in(file, 0.0);
    assert_eq!(blind.begin("new", 0.0, Clock::UNKNOWN, None), Begun::Refused(unkept()));
    assert_eq!(blind.begin_urgent("stop", 0.0, Clock::UNKNOWN, None), Begun::New);
    assert_eq!(blind.begin_urgent("stop", 0.0, Clock::UNKNOWN, None), Begun::Running);
}

#[test]
fn after_the_damage_an_id_made_since_the_hello_is_new_at_once() {
    let scratch = ide_core::testing::Scratch::new("server-session-once-since-hello");
    let file = scratch.path().join("calls.json");
    std::fs::write(&file, b"{damaged").unwrap();
    let (damage, ahead) = (1.8e12, 7.0e6);
    let once = Once::default();
    once.keep_in(file, damage);
    let clock = Clock::told(whole(damage + 5.0 + ahead), damage + 5.0);
    let begun = |made: f64, rest: &str| {
        let key = format!("session:{}{rest}", whole(made + ahead));
        once.begin(&key, damage + 9.0, clock, None) == Begun::New
    };
    assert!(begun(damage + 7.0, "-81c2"));
    assert!(!begun(damage + 3.0, "-81c2"), "it was made before the hello");
    assert!(!begun(damage + 7.0, ""), "a number alone tells no time");
}

#[test]
fn who_made_a_call_is_kept_with_it_and_one_kept_without_that_still_reads() {
    let scratch = ide_core::testing::Scratch::new("server-session-once-author");
    let file = scratch.path().join("calls.json");
    std::fs::write(&file, br#"[{"key":"old","at":0.0,"reply":{"reply":"done"}}]"#).unwrap();
    let phone = Actor {
        device: Some("d1".into()),
        ..Actor::of(ide_thread::actor::PHONE)
    };
    let before = Once::default();
    before.keep_in(file.clone(), 0.0);
    assert_eq!(
        before.begin("old", 0.0, Clock::UNKNOWN, None),
        Begun::Ended(Box::new(Reply::Done))
    );
    assert_eq!(
        before.begin("handle:h", 0.0, Clock::UNKNOWN, Some(phone.clone())),
        Begun::New
    );
    before.end("handle:h", &Reply::Done);
    before.flush();
    let kept: Vec<Entry> = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let by = |key: &str| kept.iter().find(|entry| entry.key == key).map(|entry| entry.by.clone());
    assert_eq!(by("handle:h"), Some(Some(phone)));
    assert_eq!(by("old"), Some(None));
}

#[test]
fn a_prompts_note_is_kept_over_a_restart() {
    let scratch = ide_core::testing::Scratch::new("server-session-once-prompt");
    let file = scratch.path().join("calls.json");
    let before = Once::default();
    before.keep_in(file.clone(), 0.0);
    assert_eq!(before.begin("p", 0.0, Clock::UNKNOWN, None), Begun::New);
    let prompt = Prompted {
        print: "words".into(),
        before: 2,
        session: Some(4),
    };
    before.note_prompt("p", prompt.clone());
    before.flush();
    let after = Once::default();
    after.keep_in(file, 1.0);
    assert_eq!(after.prompt("p"), Some(prompt));
}

#[test]
fn an_id_without_end_is_not_taken_by_any_call() {
    let once = Once::default();
    let long = "x".repeat(KEY_BYTES + 1);
    assert_eq!(once.begin(&long, 0.0, Clock::UNKNOWN, None), Begun::Refused(too_long()));
    assert_eq!(
        once.begin_urgent(&long, 0.0, Clock::UNKNOWN, None),
        Begun::Refused(too_long())
    );
    assert!(once.lock().taken.is_empty());
    let longest = format!("terminal:{}", "x".repeat(256));
    assert_eq!(once.begin(&longest, 0.0, Clock::UNKNOWN, None), Begun::New);
}

#[test]
fn calls_that_stop_have_room_of_their_own_which_ends_too() {
    let once = Once::default();
    let done = |n: usize| {
        let key = format!("c-{n}");
        let entry = Entry::new(&key, 0.0, None, Some(Reply::Done));
        (key, entry)
    };
    once.lock().taken.extend((0..REMEMBERED + RESERVED - 1).map(done));
    assert_eq!(once.begin_urgent("stop", 1.0, Clock::UNKNOWN, None), Begun::New);
    assert_eq!(
        once.begin_urgent("another", 1.0, Clock::UNKNOWN, None),
        Begun::Refused(full())
    );
    assert_eq!(once.begin_urgent("stop", 1.0, Clock::UNKNOWN, None), Begun::Running);
}

#[test]
fn a_call_is_weighed_before_it_is_taken() {
    let once = Once::default();
    let heavy = |bytes: usize| {
        let mut entry = Entry::new("heavy", 0.0, None, Some(Reply::Done));
        entry.weight.1 = bytes;
        entry
    };
    let light = Entry::new("new", 1.0, None, None).weight.1;
    for (bytes, fits) in [(REMEMBERED_BYTES - light, true), (REMEMBERED_BYTES - light + 1, false)] {
        once.lock().taken = HashMap::from([("heavy".to_owned(), heavy(bytes))]);
        let begun = once.begin("new", 1.0, Clock::UNKNOWN, None);
        assert_eq!(begun == Begun::New, fits, "{begun:?}");
    }
}

#[test]
fn what_may_have_run_before_the_damage_fills_no_table_either() {
    let scratch = ide_core::testing::Scratch::new("server-session-once-damage-full");
    let file = scratch.path().join("calls.json");
    std::fs::write(&file, b"{damaged").unwrap();
    let once = Once::default();
    once.keep_in(file, 10.0);
    let entry = || Entry::new("c", 10.0, None, Some(Reply::Done));
    (once.lock().taken).extend((0..REMEMBERED).map(|n| (format!("c-{n}"), entry())));
    let lost = Begun::Ended(Box::new(unclear(LOST)));
    for _ in 0..2 {
        assert_eq!(once.begin("lost", 11.0, Clock::UNKNOWN, None), lost);
    }
    assert_eq!(once.lock().taken.len(), REMEMBERED);
}
