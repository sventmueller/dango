use super::*;

fn message(text: &str) -> UserMessage {
    UserMessage {
        text: text.into(),
        ..UserMessage::default()
    }
}

fn pending(text: &str, command: Option<&str>, stage: Stage) -> Pending {
    Pending {
        message: message(text),
        command: command.map(str::to_string),
        stage,
        steered: false,
        buffers: Vec::new(),
        since: None,
    }
}

#[test]
fn a_message_for_the_running_turn_stays_one_over_a_restart_and_an_older_outbox_still_loads() {
    let steered = Pending {
        steered: true,
        ..pending("steered", Some("c1"), Stage::Unclear)
    };
    let json = serde_json::to_string(&steered).unwrap();
    assert_eq!(serde_json::from_str::<Pending>(&json).unwrap(), steered);
    let restored = Restored::of(Saved {
        pending: vec![steered],
        ..Saved::default()
    });
    assert!(restored.unclear[0].steered, "asked after as what it was");
    let older = json.replace(r#""steered":true,"#, "").replace(r#","steered":true"#, "");
    assert!(
        !older.contains(r#""steered":"#),
        "as the version before wrote it: {older}"
    );
    assert!(!serde_json::from_str::<Pending>(&older).unwrap().steered);
}

#[test]
fn a_prompt_is_asked_after_only_while_the_server_remembers_its_id() {
    let mut handed = pending("a", Some("c1"), Stage::Unclear);
    assert!(
        !handed.stale_at(1_000_000, ASK_WITHIN),
        "an outbox that did not say when is asked after"
    );
    handed.since = Some(1_000_000);
    assert!(!handed.stale_at(1_000_000 + ASK_WITHIN.as_secs() - 1, ASK_WITHIN));
    assert!(
        handed.stale_at(1_000_000 + ASK_WITHIN.as_secs(), ASK_WITHIN),
        "then it goes back to the user (F12)"
    );
    let restored = Restored::of(Saved {
        pending: vec![pending("b", Some("c2"), Stage::Sending)],
        ..Saved::default()
    });
    assert!(
        restored.unclear[0].since.is_some(),
        "a restart starts the time of an older outbox's prompt"
    );
}

#[test]
fn an_outbox_survives_its_file_with_draft_and_attachments() {
    let dir = ide_core::testing::scratch("outbox");
    let file = file_in(dir.path(), "thread-1").unwrap();
    let saved = Saved {
        pending: vec![Pending {
            message: UserMessage {
                attachments: vec![Attachment::Image {
                    name: None,
                    media_type: "image/png".into(),
                    data: std::sync::Arc::from(&b"png"[..]),
                }],
                ..message("look")
            },
            command: Some("c1".into()),
            stage: Stage::Sending,
            steered: false,
            buffers: Buffer::of(&[
                (PathBuf::from("/work/a.rs"), b"fn main() {}".to_vec()),
                (PathBuf::from("/work/b.bin"), vec![0xff, 0x00]),
            ]),
            since: Some(7),
        }],
        draft: Draft {
            text: "half typed".into(),
            attachments: Vec::new(),
        },
        ..Saved::default()
    };
    write(&file, &saved).unwrap();
    assert_eq!(read(&file).unwrap(), Some(saved));
    write(&file, &Saved::default()).unwrap();
    assert!(!file.exists(), "an empty outbox leaves no file");
    assert_eq!(read(&file).unwrap(), None);
}

#[test]
fn a_restart_queues_what_waited_asks_after_what_has_a_command_and_gives_back_the_rest() {
    let mut waited = pending("queued", None, Stage::Queued);
    waited.message.message_id = Some("waiting-x".into());
    let restored = Restored::of(Saved {
        pending: vec![
            waited,
            pending("with command", Some("c1"), Stage::Sending),
            pending("unclear", Some("c2"), Stage::Unclear),
            pending("without command", None, Stage::Sending),
        ],
        ..Saved::default()
    });
    assert_eq!(restored.queue, vec![message("queued")]);
    let unclear: Vec<Pending> = (restored.unclear.into_iter())
        .map(|pending| Pending { since: None, ..pending })
        .collect();
    assert_eq!(
        unclear,
        vec![
            pending("with command", Some("c1"), Stage::Unclear),
            pending("unclear", Some("c2"), Stage::Unclear)
        ]
    );
    assert_eq!(restored.give_back, vec![message("without command")]);
}

#[test]
fn the_outbox_is_bounded_by_count_and_bytes() {
    let held: Vec<UserMessage> = (0..MAX_PROMPTS - 1).map(|n| message(&n.to_string())).collect();
    assert!(has_room(&held, &message("one more")));
    let full: Vec<UserMessage> = (0..MAX_PROMPTS).map(|n| message(&n.to_string())).collect();
    assert!(!has_room(&full, &message("too many")));
    let big = message(&"x".repeat(MAX_BYTES));
    assert!(has_room(&[], &big));
    assert!(!has_room(&[message("a")], &big));
}

fn wanted(thread: &str, session: Option<&str>, fresh: bool) -> Wanted {
    Wanted {
        thread: thread.into(),
        session: session.map(str::to_string),
        fresh,
        cwd: "/p".into(),
        agent: "claude".into(),
        open: vec!["open".into()],
        last: false,
    }
}

fn kept(text: &str, session: Option<&str>, cwd: &str) -> Saved {
    Saved {
        pending: vec![pending(text, None, Stage::Queued)],
        session: session.map(str::to_string),
        cwd: Some(cwd.into()),
        agent: Some("claude".into()),
        ..Saved::default()
    }
}

#[test]
fn a_tab_finds_its_outbox_by_thread_else_by_session_else_its_folders_orphans() {
    let dir = ide_core::testing::scratch("outbox-find");
    let dir = dir.path();
    assert_eq!(find(dir, &wanted("t1", Some("s1"), false)), Found::Nothing);
    let own = kept("own", Some("s1"), "/p");
    write(&file_in(dir, "t1").unwrap(), &own).unwrap();
    assert_eq!(find(dir, &wanted("t1", Some("s1"), false)), Found::Own(own.clone()));
    let other = file_in(dir, "t1").unwrap();
    assert_eq!(
        find(dir, &wanted("t2", Some("s1"), false)),
        Found::Moved(own, other.clone()),
        "the session came back under a new thread id"
    );
    assert_eq!(find(dir, &wanted("t2", Some("s9"), false)), Found::Nothing);
    write(&other, &Saved::default()).unwrap();
    let orphan = kept("never started", None, "/p");
    write(&file_in(dir, "t3").unwrap(), &orphan).unwrap();
    write(&file_in(dir, "elsewhere").unwrap(), &kept("other folder", None, "/q")).unwrap();
    write(&file_in(dir, "open").unwrap(), &kept("an open tab's", None, "/p")).unwrap();
    assert_eq!(
        find(dir, &wanted("t4", None, true)),
        Found::Orphans(vec![(orphan, file_in(dir, "t3").unwrap())])
    );
    assert_eq!(
        find(dir, &wanted("t4", None, false)),
        Found::Nothing,
        "only a new conversation takes them"
    );
}

#[test]
fn only_a_plain_thread_id_names_a_file() {
    let dir = Path::new("/data");
    assert_eq!(file_in(dir, "ab-1_c"), Some(dir.join("ab-1_c.json")));
    assert_eq!(file_in(dir, "../x"), None);
    assert_eq!(file_in(dir, ""), None);
}

#[test]
fn a_copied_session_in_another_folder_or_of_another_machine_keeps_its_prompts() {
    let dir = ide_core::testing::scratch("outbox-copied");
    let dir = dir.path();
    let wanted = wanted("new", Some("s1"), false);
    let elsewhere = kept("other folder", Some("s1"), "/q");
    let there = Saved {
        folder: Some("/copy-of-b".into()),
        ..kept("other machine", Some("s1"), "/p")
    };
    let other_agent = Saved {
        agent: Some("codex".into()),
        ..kept("other agent", Some("s1"), "/p")
    };
    for (name, saved) in [("a", &elsewhere), ("b", &there), ("c", &other_agent)] {
        write(&file_in(dir, name).unwrap(), saved).unwrap();
    }
    assert_eq!(find(dir, &wanted), Found::Nothing);
    let same = Saved {
        folder: Some("/p".into()),
        ..kept("same tab", Some("s1"), "/on/the/server")
    };
    let file = file_in(dir, "d").unwrap();
    write(&file, &same).unwrap();
    assert_eq!(find(dir, &wanted), Found::Moved(same, file));
}

#[test]
fn a_damaged_outbox_goes_out_of_the_way_and_is_not_lost() {
    let dir = ide_core::testing::scratch("outbox-damaged");
    let own = file_in(dir.path(), "t1").unwrap();
    std::fs::write(&own, b"{\"pending\": [").unwrap();
    assert_eq!(find(dir.path(), &wanted("t1", None, false)), Found::Nothing);
    assert!(!own.exists());
    let copy = std::fs::read(own.with_extension("json.bad")).unwrap();
    assert_eq!(copy, b"{\"pending\": [");
}

#[test]
fn an_outbox_that_cannot_be_read_stays_and_comes_back_with_a_later_start() {
    use std::os::unix::fs::PermissionsExt;
    let dir = ide_core::testing::scratch("outbox-unreadable");
    let dir = dir.path();
    let own = file_in(dir, "t1").unwrap();
    let before = kept("before", None, "/p");
    write(&own, &before).unwrap();
    let allow = |path: &Path, mode| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    allow(&own, 0o000);
    assert!(
        std::fs::read(&own).is_err(),
        "the superuser reads every file, so this needs a user's account"
    );
    let looks = wanted("t1", None, false);
    assert_eq!(find(dir, &looks), Found::Unreadable);
    assert!(own.exists(), "it may be read the next time");
    let last = Wanted {
        last: true,
        ..looks.clone()
    };
    assert_eq!(find(dir, &last), Found::Nothing);
    let since = kept("since", None, "/p");
    write(&own, &since).unwrap();
    allow(&aside(&own), 0o600);
    assert_eq!(find(dir, &looks), Found::Moved(before.and(since), aside(&own)));
}

#[test]
fn a_tab_that_ends_before_it_read_its_outbox_adds_to_it() {
    let dir = ide_core::testing::scratch("outbox-add");
    let dir = dir.path();
    let wanted = wanted("t1", Some("s1"), false);
    let own = file_in(dir, "t1").unwrap();
    let texts = || -> Vec<String> {
        let saved = read(&own).unwrap().unwrap();
        saved.pending.into_iter().map(|pending| pending.message.text).collect()
    };
    let elsewhere = file_in(dir, "earlier").unwrap();
    write(&elsewhere, &kept("moved", Some("s1"), "/p")).unwrap();
    add(dir, &wanted, kept("first", Some("s1"), "/p")).unwrap();
    assert_eq!(texts(), ["moved", "first"]);
    assert!(!elsewhere.exists(), "its prompts are in the tab's own file");
    add(dir, &wanted, kept("second", Some("s1"), "/p")).unwrap();
    assert_eq!(texts(), ["moved", "first", "second"]);
}

#[test]
fn a_message_that_comes_back_stands_before_what_was_typed_since_and_attaches_nothing_twice() {
    let text = |name: &str| Attachment::File {
        path: name.into(),
        lines: None,
    };
    let back = UserMessage {
        attachments: vec![text("a")],
        ..message("first")
    };
    assert_eq!(
        returned(&back, "then", vec![text("a"), text("b")]),
        ("first\n\nthen".to_string(), vec![text("a"), text("b")])
    );
    assert_eq!(returned(&back, " ", Vec::new()).0, "first");
    assert_eq!(returned(&message(""), "then", Vec::new()).0, "then");
}
