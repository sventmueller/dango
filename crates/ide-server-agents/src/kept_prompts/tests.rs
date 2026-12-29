use std::sync::Arc;

use super::*;

fn turn(n: u64) -> TurnId {
    serde_json::from_str(&n.to_string()).expect("a turn")
}

fn with_image(text: &str, data: &[u8]) -> Prompt {
    let mut prompt = Prompt::new(text);
    prompt.message.attachments.push(Attachment::Image {
        name: None,
        media_type: "image/png".into(),
        data: Arc::from(data.to_vec()),
    });
    prompt
}

fn place() -> Place {
    Place {
        conversation: Some("conv".into()),
        tab: Some("t1".into()),
        thread: None,
    }
}

/// What `dir` holds, as a server started after a crash reads it.
fn after_a_crash(dir: &Path) -> Kept {
    let mut kept = Kept::default();
    kept.keep_in(dir.to_path_buf());
    kept
}

/// Where one of `turns` stands, the others taken.
fn stands(turns: &'static [(u64, Stand)]) -> impl Fn(TurnId) -> Stand {
    move |asked| {
        (turns.iter())
            .find(|(n, _)| turn(*n) == asked)
            .map_or(Stand::Taken, |(_, stand)| *stand)
    }
}

#[test]
fn a_waiting_prompt_outlives_a_restart_with_its_images_and_goes_once_its_agent_took_it() {
    let scratch = ide_core::testing::Scratch::new("server-kept-prompts");
    let dir = scratch.path().join("server-prompts");
    let mut before = after_a_crash(&dir);
    let first = with_image("look", b"png bytes");
    for (key, prompt, n) in [
        ("c-1", &first, 2),
        ("c-2", &Prompt::new("then this"), 3),
        ("c-3", &first, 1),
    ] {
        before.add(key, place(), prompt, (Some((1, turn(n))), None)).unwrap();
        before.write(key).unwrap();
    }
    before.heard(1, stands(&[(2, Stand::Waits), (3, Stand::Waits)]));
    assert!(!before.holds("c-3"), "one its agent took is let go");
    drop(before);

    let mut after = after_a_crash(&dir);
    assert_eq!(after.places(), [(place(), Vec::new())]);
    let by_tab = Place {
        tab: Some("t1".into()),
        ..Place::default()
    };
    let due = after.due(&by_tab);
    let keys: Vec<&str> = due.iter().map(|due| due.key.as_str()).collect();
    assert_eq!(keys, ["c-1", "c-2"], "in their order");
    assert_eq!(due[0].prompt, first, "with the image's bytes");
    after.queued("c-1", Some((7, turn(1))));
    after.queued("c-2", Some((7, turn(2))));
    assert!(after.due(&place()).is_empty(), "queued once only");
    after.heard(7, stands(&[]));
    assert!(!after.holds("c-1") && !after.holds("c-2"));
    assert!(after_a_crash(&dir).places().is_empty(), "nothing is left on the disk");
}

#[test]
fn the_disk_tells_at_each_step_whether_a_prompt_was_handed_over() {
    let scratch = ide_core::testing::Scratch::new("server-kept-steps");
    let dir = scratch.path().join("server-prompts");
    let on_disk = || (after_a_crash(&dir).due(&place()).into_iter()).map(|due| (due.key, due.handed.is_some()));
    let mut kept = after_a_crash(&dir);
    kept.add("c-1", place(), &Prompt::new("x"), (Some((1, turn(1))), None))
        .unwrap();
    assert_eq!(on_disk().count(), 0, "nothing answered for it yet");
    kept.hand(1, turn(1)).unwrap();
    assert_eq!(
        on_disk().collect::<Vec<_>>(),
        [("c-1".into(), true)],
        "in one write, before it goes"
    );
    kept.heard(1, stands(&[(1, Stand::Open)]));
    assert_eq!(on_disk().count(), 1, "handed over is not taken (E474)");
    kept.add("c-2", place(), &Prompt::new("y"), (Some((1, turn(2))), None))
        .unwrap();
    kept.write("c-2").unwrap();
    assert_eq!(
        on_disk().collect::<Vec<_>>(),
        [("c-1".into(), true), ("c-2".into(), false)]
    );
    kept.heard(1, stands(&[(2, Stand::Waits)]));
    assert_eq!(on_disk().collect::<Vec<_>>(), [("c-2".into(), false)], "taken");
    kept.hand(1, turn(2)).unwrap();
    kept.heard(1, stands(&[(2, Stand::Waits)]));
    assert_eq!(
        on_disk().collect::<Vec<_>>(),
        [("c-2".into(), false)],
        "taken back from its agent"
    );
}

#[test]
fn an_agents_end_keeps_what_it_may_have_and_what_waited_also_what_its_client_is_to_take_back() {
    let mut kept = Kept::default();
    let asked = [(1, None), (2, Some(5)), (3, Some(6)), (4, None), (5, None), (6, None)];
    for (n, asker) in asked {
        let key = format!("c-{n}");
        kept.add(&key, place(), &Prompt::new("x"), (Some((1, turn(n))), asker))
            .unwrap();
        kept.write(&key).unwrap();
    }
    kept.hand(1, turn(1)).unwrap();
    kept.hand(1, turn(5)).unwrap();
    let stand = stands(&[
        (1, Stand::Open),
        (2, Stand::Waits),
        (3, Stand::Goes),
        (4, Stand::Waits),
        (5, Stand::Absent),
    ]);
    assert!(kept.gone(1, stand, |client| client == 5), "one may have been taken");
    let due: Vec<(String, bool)> = (kept.due(&place()).into_iter())
        .map(|due| (due.key, due.handed.is_some()))
        .collect();
    assert_eq!(
        due,
        [
            ("c-1".into(), true),
            ("c-3".into(), false),
            ("c-4".into(), false),
            ("c-5".into(), false)
        ],
        "the second waits for the client that follows the session"
    );
    assert!(kept.is_unclear("c-2"), "and never goes again by itself");
}

#[test]
fn an_unclear_prompt_stays_until_the_user_goes_on_or_closes_the_tab() {
    let scratch = ide_core::testing::Scratch::new("server-kept-unclear");
    let dir = scratch.path().join("server-prompts");
    let mut kept = after_a_crash(&dir);
    for key in ["c-1", "c-2"] {
        kept.add(key, place(), &Prompt::new("x"), (None, None)).unwrap();
        kept.write(key).unwrap();
    }
    kept.unclear("c-1", 1);
    assert!(!kept.holds("c-1") && kept.is_unclear("c-1"));
    assert!(
        kept.due(&place()).iter().all(|due| due.key == "c-2"),
        "told once in a run"
    );
    let again = after_a_crash(&dir);
    assert!(again.due(&place())[0].unclear, "and again after a restart");
    assert_eq!(again.places().len(), 1, "for which alone no tab starts");
    kept.queued("c-2", Some((1, turn(1))));
    kept.heard(1, stands(&[(1, Stand::Open)]));
    assert!(kept.is_unclear("c-1"));
    kept.heard(1, stands(&[]));
    assert!(!kept.is_unclear("c-1"), "the agent took the next prompt");

    let mut closed = again;
    closed.closed(&place());
    assert!(after_a_crash(&dir).due(&place()).is_empty());
}

#[test]
fn a_prompt_the_server_cannot_keep_is_refused_and_none_is_dropped_for_room() {
    let mut kept = Kept::default();
    for n in 0..PROMPTS {
        let queued = Some((1, turn(n as u64)));
        kept.add(&format!("c-{n}"), Place::default(), &Prompt::new("x"), (queued, None))
            .unwrap();
    }
    let more = kept.add(
        "more",
        Place::default(),
        &Prompt::new("x"),
        (Some((1, turn(999))), None),
    );
    assert_eq!(more, Err(full()));
    assert!(kept.holds("c-0"), "no older prompt went for room");

    let scratch = ide_core::testing::Scratch::new("server-kept-prompts-unwritable");
    let locked = scratch.path().join("prompts");
    std::fs::create_dir(&locked).unwrap();
    let allow = |mode| {
        std::fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
    };
    allow(0o500);
    let mut unwritable = after_a_crash(&locked);
    let queued = Some((1, turn(1)));
    unwritable
        .add("c", Place::default(), &Prompt::new("x"), (queued, None))
        .unwrap();
    assert_eq!(
        unwritable.hand(1, turn(1)),
        Err(Wait::Told(Explained(held_back().to_owned()))),
        "so it does not go"
    );
    assert_eq!(unwritable.write("c"), Err(unkept()));
    assert!(!unwritable.holds("c"));

    allow(0o700);
    unwritable
        .add("d", Place::default(), &Prompt::new("x"), (queued, None))
        .unwrap();
    unwritable.write("d").unwrap();
    allow(0o500);
    assert_eq!(
        unwritable.hand(1, turn(1)),
        Err(Wait::Told(Explained(held_back().to_owned())))
    );
    assert!(unwritable.holds("d"), "one answered for waits for room");
    allow(0o700);
    assert_eq!(unwritable.hand(1, turn(1)), Ok(()));
}

#[test]
fn a_prompt_that_waits_for_its_conversation_takes_no_room_from_the_others() {
    let mut kept = Kept::default();
    for n in 0..PROMPTS {
        let key = format!("c-{n}");
        let queued = Some((1, turn(n as u64)));
        kept.add(&key, Place::default(), &Prompt::new("x"), (queued, None))
            .unwrap();
        kept.write(&key).unwrap();
    }
    let more = |kept: &mut Kept| kept.add("more", place(), &Prompt::new("x"), (Some((2, turn(1))), None));
    assert_eq!(more(&mut kept), Err(full()));
    kept.gone(1, |_| Stand::Waits, |_| false);
    assert_eq!(more(&mut kept), Ok(()));
    assert!(kept.holds("c-0"), "and none is dropped");
}

#[test]
fn prompts_whose_conversations_never_run_again_do_not_fill_the_disk_without_end() {
    let mut kept = Kept::default();
    let mut add = |n: usize| {
        let turn = turn(n as u64);
        let added = kept.add(&format!("c-{n}"), place(), &Prompt::new("x"), (Some((1, turn)), None));
        kept.gone(1, |_| Stand::Waits, |_| false);
        added
    };
    for n in 0..KEPT {
        add(n).unwrap();
    }
    assert_eq!(add(KEPT), Err(full()));
    assert!(kept.holds("c-0"), "and none is dropped");
}

fn file_in(dir: &Path) -> PathBuf {
    let files = ide_core::atomic_write::json_files(dir).unwrap();
    let [file] = files.as_slice() else {
        panic!("one prompt: {files:?}");
    };
    file.clone()
}

#[test]
fn a_damaged_prompt_is_due_as_unclear_where_its_file_says_it_belongs() {
    for content in [&b"{damaged"[..], b""] {
        let scratch = ide_core::testing::Scratch::new("server-kept-damaged");
        let dir = scratch.path().join("server-prompts");
        let mut before = after_a_crash(&dir);
        let place = Place {
            thread: Some("t1a-2b-3".into()),
            ..place()
        };
        before
            .add("c-1", place, &with_image("look", b"png"), (Some((1, turn(1))), None))
            .unwrap();
        before.write("c-1").unwrap();
        drop(before);
        let file = file_in(&dir);
        std::fs::write(&file, content).unwrap();

        let mut after = after_a_crash(&dir);
        assert_eq!(after.prompts().count(), 0, "its text is not known");
        let by_tab = Place {
            tab: Some("t1".into()),
            ..Place::default()
        };
        let due = after.due(&by_tab);
        assert!(matches!(due.as_slice(), [due] if due.unclear && due.damaged), "{due:?}");
        after
            .add("c-2", by_tab.clone(), &Prompt::new("x"), (Some((1, turn(2))), None))
            .unwrap();
        after.write("c-2").unwrap();
        assert_eq!(
            after_a_crash(&dir).due(&by_tab).len(),
            2,
            "the next one writes over nothing"
        );
        after.unclear(&due[0].key, 1);
        after.heard(1, stands(&[]));
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            0,
            "nothing of it stays behind"
        );
    }
}

#[test]
fn the_file_of_a_prompt_names_the_same_fields_for_every_server() {
    let scratch = ide_core::testing::Scratch::new("server-kept-format");
    let dir = scratch.path().join("server-prompts");
    let mut kept = after_a_crash(&dir);
    kept.add("c-1", place(), &Prompt::new("x"), (Some((1, turn(1))), None))
        .unwrap();
    kept.write("c-1").unwrap();
    kept.unclear("c-1", 1);
    let written: serde_json::Value = serde_json::from_slice(&std::fs::read(file_in(&dir)).unwrap()).unwrap();
    let expected = serde_json::json!({
        "key": "c-1",
        "order": 1,
        "conversation": "conv",
        "tab": "t1",
        "thread": null,
        "handed": null,
        "unclear": true,
        "prompt": serde_json::to_value(Prompt::new("x")).unwrap(),
    });
    assert_eq!(written, expected);

    let earliest = serde_json::json!({ "key": "c-1", "order": 1, "prompt": expected["prompt"], "tab": "t1" });
    std::fs::write(file_in(&dir), earliest.to_string()).unwrap();
    let due = after_a_crash(&dir).due(&place());
    assert!(matches!(due.as_slice(), [due] if !due.unclear && !due.damaged && due.handed.is_none()));
}

#[test]
fn a_prompt_whose_image_was_lost_is_told_with_its_text() {
    let scratch = ide_core::testing::Scratch::new("server-kept-image-lost");
    let dir = scratch.path().join("server-prompts");
    let mut before = after_a_crash(&dir);
    before
        .add("c-1", place(), &with_image("look", b"png"), (Some((1, turn(1))), None))
        .unwrap();
    before.write("c-1").unwrap();
    std::fs::remove_file(dir.join("1-0.image")).unwrap();
    let due = after_a_crash(&dir).due(&place());
    assert!(
        matches!(due.as_slice(), [due] if due.unclear && !due.damaged && due.prompt.message.text == "look"),
        "{due:?}"
    );
}

#[test]
fn a_prompt_nobody_comes_back_to_is_told_in_the_next_session_that_starts() {
    let scratch = ide_core::testing::Scratch::new("server-kept-stray");
    let dir = scratch.path().join("server-prompts");
    let mut before = after_a_crash(&dir);
    let thread = |id: &str| Place {
        thread: Some(id.into()),
        ..Place::default()
    };
    let kept = [
        ("tabbed", place()),
        ("threaded", thread("t9")),
        ("nowhere", Place::default()),
    ];
    for (n, (key, place)) in (1..).zip(kept) {
        before
            .add(key, place, &Prompt::new("x"), (Some((1, turn(n))), None))
            .unwrap();
        before.write(key).unwrap();
    }
    let keys = |due: Vec<Due>| (due.into_iter()).map(|due| (due.key, due.unclear)).collect::<Vec<_>>();
    let mut after = after_a_crash(&dir);
    let (long_ago, later) = (
        SystemTime::UNIX_EPOCH,
        SystemTime::now() + std::time::Duration::from_secs(60),
    );
    after.give_up(long_ago, |_| false);
    assert_eq!(keys(after.due(&thread("other"))), [("nowhere".into(), true)]);
    assert_eq!(
        keys(after.due(&thread("t9"))),
        [("threaded".into(), false), ("nowhere".into(), true)],
        "its own thread still sends it"
    );
    after.give_up(later, |tab| tab == "t1");
    assert_eq!(
        keys(after.due(&thread("other"))),
        [("threaded".into(), true), ("nowhere".into(), true)],
        "a tab still open tells of its own"
    );
}

#[test]
fn a_print_tells_images_apart() {
    let a = with_image("same", b"a");
    let b = with_image("same", b"b");
    assert_ne!(print(&a.message), print(&b.message));
    assert_eq!(print(&Prompt::new(" same ").message), "same");
}

#[test]
fn a_long_prompt_is_noted_short_and_still_found_also_as_an_earlier_server_noted_it() {
    let mut thread = Thread::new(ide_thread::ThreadId::from("t"), "claude", Path::new("/w"));
    let long = "long words ".repeat(1000);
    for text in [long.as_str(), "short", long.as_str()] {
        thread.apply(ide_thread::Update::Put {
            lane: Lane::Main,
            key: None,
            at: std::time::SystemTime::now(),
            entry: EntryKind::UserMessage(Prompt::new(text).message),
        });
    }
    let whole = print(&Prompt::new(long).message);
    let noted = noted_print(whole.clone());
    assert!(noted.len() < 40, "{noted}");
    assert_eq!(count_noted(&thread, &noted), 2);
    assert_eq!(count_noted(&thread, &whole), 2);
    assert_eq!(noted_print("short".into()), "short");
    assert_eq!(count_noted(&thread, "short"), 1);
}

#[test]
fn a_prompt_under_a_key_that_waits_changes_nothing_of_the_one_there() {
    let mut kept = Kept::default();
    let add = |kept: &mut Kept, text: &str, session| {
        kept.add("c", place(), &Prompt::new(text), (Some((session, turn(1))), None))
    };
    add(&mut kept, "mine", 1).unwrap();
    assert_eq!(add(&mut kept, "other", 2), Err(Refusal::of(refusal::RUNNING)));
    assert_eq!(kept.queued_in("c"), Some(1));

    kept.unclear("c", 1);
    for n in 0..PROMPTS {
        let queued = Some((1, turn(n as u64)));
        kept.add(&format!("c-{n}"), place(), &Prompt::new("x"), (queued, None))
            .unwrap();
    }
    assert_eq!(add(&mut kept, "again", 2), Err(full()));
    assert!(kept.is_unclear("c"), "one refused for want of room replaces nothing");
}

#[test]
fn a_prompt_kept_by_an_earlier_server_is_known_by_the_bare_id_and_its_text() {
    let mut kept = Kept::default();
    kept.add("x", place(), &Prompt::new("mine"), (None, None)).unwrap();
    let print = |text: &str| noted_print(print(&Prompt::new(text).message));
    assert_eq!(kept.is_unclear_as("session:x", &print("mine")), Some(false));
    assert_eq!(
        kept.is_unclear_as("session:x", &print("other")),
        None,
        "an iPhone's command of the same id"
    );
}

#[test]
fn a_prompt_given_back_or_cancelled_never_goes_again_where_the_disk_took_no_more() {
    let scratch = ide_core::testing::Scratch::new("server-kept-withdrawn");
    let dir = scratch.path().join("server-prompts");
    let allow = |mode| {
        std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
    };
    for cancelled in [false, true] {
        let mut kept = after_a_crash(&dir);
        kept.add("c", place(), &Prompt::new("x"), (Some((1, turn(1))), Some(5)))
            .unwrap();
        kept.write("c").unwrap();
        allow(0o500);
        if cancelled {
            kept.ended(1, Some(5));
        } else {
            kept.gone(1, |_| Stand::Waits, |client| client == 5);
        }
        let after = after_a_crash(&dir);
        let due = after.due(&place());
        assert!(
            matches!(due.as_slice(), [due] if due.unclear && due.damaged == cancelled),
            "{due:?}"
        );
        assert!(after.places().is_empty(), "no tab starts for it");
        allow(0o700);
        kept.catch_up();
        assert_eq!(after_a_crash(&dir).due(&place()).len(), usize::from(!cancelled));
        kept.forget("c");
        assert!(after_a_crash(&dir).due(&place()).is_empty());
    }
}

#[test]
fn a_prompt_written_ahead_goes_without_another_write_and_leaves_nothing_where_it_does_not_go() {
    let scratch = ide_core::testing::Scratch::new("server-kept-ahead");
    let dir = scratch.path().join("server-prompts");
    let files = || std::fs::read_dir(&dir).map_or(0, Iterator::count);
    let on_disk = || (after_a_crash(&dir).due(&place()).into_iter()).map(|due| (due.key, due.handed.is_some()));
    let mut kept = after_a_crash(&dir);
    let prompt = with_image("look", b"png bytes");

    let mut refused = kept.ahead("c-0", place(), &prompt, (1, true)).unwrap();
    refused.write();
    assert_eq!(files(), 2);
    drop(refused);
    assert_eq!(files(), 0, "nothing answers for it");

    let mut goes = kept.ahead("c-1", place(), &prompt, (1, true)).unwrap();
    goes.write();
    kept.add("c-1", place(), &prompt, (Some((1, turn(1))), None)).unwrap();
    kept.adopt(goes);
    let file = || {
        std::fs::read_dir(&dir)
            .unwrap()
            .map(|file| file.unwrap().metadata().unwrap().modified().unwrap())
    };
    let before: Vec<_> = file().collect();
    kept.hand(1, turn(1)).unwrap();
    kept.write("c-1").unwrap();
    assert_eq!(file().collect::<Vec<_>>(), before, "one write was enough");
    assert_eq!(on_disk().collect::<Vec<_>>(), [("c-1".into(), true)]);
    kept.heard(1, stands(&[]));
    assert_eq!(files(), 0);

    let mut waits = kept.ahead("c-2", place(), &prompt, (1, true)).unwrap();
    waits.write();
    kept.add("c-2", place(), &prompt, (Some((1, turn(2))), None)).unwrap();
    kept.adopt(waits);
    kept.write("c-2").unwrap();
    assert_eq!(
        on_disk().collect::<Vec<_>>(),
        [("c-2".into(), false)],
        "the guess that it goes at once was wrong"
    );

    let mut other = kept.ahead("c-3", place(), &Prompt::new("x"), (1, false)).unwrap();
    other.write();
    kept.add("c-3", Place::default(), &Prompt::new("x"), (Some((1, turn(3))), None))
        .unwrap();
    kept.adopt(other);
    assert_eq!(on_disk().count(), 1, "it was written for another place");
    kept.write("c-3").unwrap();
    assert_eq!(files(), 3);
}

#[test]
fn a_note_that_is_put_off_holds_the_prompt_until_the_disk_has_it() {
    let scratch = ide_core::testing::Scratch::new("server-kept-put-off");
    let dir = scratch.path().join("server-prompts");
    let mut kept = after_a_crash(&dir);
    for n in 1..=2 {
        let key = format!("c-{n}");
        kept.add(&key, place(), &Prompt::new("x"), (Some((1, turn(n))), None))
            .unwrap();
        kept.write(&key).unwrap();
    }
    let (tell, told) = std::sync::mpsc::channel();
    kept.put_off(Some(Arc::new(move |session| tell.send(session).unwrap())));
    assert_eq!(kept.hand(1, turn(1)), Err(Wait::Noting));
    assert_eq!(told.recv().unwrap(), 1);
    let due = after_a_crash(&dir).due(&place());
    assert!(due[0].handed.is_some(), "on the disk before it goes");
    assert_eq!(kept.hand(1, turn(1)), Ok(()));

    assert_eq!(kept.hand(1, turn(2)), Err(Wait::Noting));
    kept.ended(1, None);
    assert_eq!(told.recv().unwrap(), 1);
    assert!(
        after_a_crash(&dir).places().is_empty(),
        "a late note brings no prompt back"
    );
}

#[test]
fn a_note_the_disk_refuses_is_told_and_tried_again() {
    let scratch = ide_core::testing::Scratch::new("server-kept-put-off-refused");
    let dir = scratch.path().join("server-prompts");
    let mut kept = after_a_crash(&dir);
    kept.add("c-1", place(), &Prompt::new("x"), (Some((1, turn(1))), None))
        .unwrap();
    kept.write("c-1").unwrap();
    let allow = |mode| {
        std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
    };
    let (tell, told) = std::sync::mpsc::channel();
    kept.put_off(Some(Arc::new(move |session| tell.send(session).unwrap())));
    allow(0o500);
    assert_eq!(kept.hand(1, turn(1)), Err(Wait::Noting));
    told.recv().unwrap();
    assert_eq!(
        kept.hand(1, turn(1)),
        Err(Wait::Told(Explained(held_back().to_owned())))
    );
    allow(0o700);
    assert_eq!(kept.hand(1, turn(1)), Err(Wait::Noting));
    told.recv().unwrap();
    assert_eq!(kept.hand(1, turn(1)), Ok(()));
}
