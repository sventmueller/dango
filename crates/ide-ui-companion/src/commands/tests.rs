use super::*;

#[test]
fn this_mac_seals_once_an_iphone_did() {
    let cx = State::default();
    assert!(!private(&cx, "t".into()).is_sealed());
    note_sealed(&cx, false);
    assert!(!private(&cx, "t".into()).is_sealed());
    note_sealed(&cx, true);
    note_sealed(&cx, false);
    assert_eq!(
        private(&cx, "t".into()),
        Value::Private {
            text: "t".into(),
            sealed: true
        }
    );
}

#[test]
fn a_command_runs_once_and_is_forgotten_after_its_lifetime() {
    let command = |id: &str, sent: f64| Command {
        id: id.into(),
        sent,
        action: Action::Stop { session: "s".into() },
    };
    let mut done = HashMap::new();
    assert!(remember(&mut done, &command("a", 0.0), 1_000.0));
    assert!(!remember(&mut done, &command("a", 0.0), 2_000.0));
    let later = COMMAND_LIFETIME_MS + 1_000.0;
    assert!(remember(&mut done, &command("b", later - 10.0), later));
    assert_eq!(done.len(), 1, "the expired one is forgotten");
    assert!(!remember(&mut done, &command("b", later - 10.0), later + 5.0));
}

#[test]
fn only_commands_sent_around_or_before_the_launch_and_not_done_look_for_an_earlier_answer() {
    let command = |id: &str, sent: f64, session: &str| {
        let command = Command {
            id: id.into(),
            sent,
            action: Action::Stop {
                session: session.into(),
            },
        };
        (command.record(), Some(command))
    };
    let launched = 10.0 * COMMAND_AHEAD_MS;
    let commands = [
        command("before", launched - 1.0, "mac-1"),
        command("ahead", launched + 1.0, "mac-1"),
        command("after", launched + COMMAND_AHEAD_MS, "mac-1"),
        command("done", launched - 1.0, "mac-1"),
        command("other", launched - 1.0, "else-1"),
        ("cmd-unreadable".to_owned(), None),
    ];
    let done = HashMap::from([("done".to_owned(), launched - 1.0)]);
    assert_eq!(
        earlier(&commands, "mac", &done, launched),
        [receipt_record("before"), receipt_record("ahead")]
    );
}

#[test]
fn a_prompts_images_become_attachments_from_their_fields() {
    let image = |field: &str, media_type: &str| Image {
        name: None,
        media_type: media_type.into(),
        field: field.into(),
        data: None,
    };
    let images = [
        image("image0", "image/jpeg"),
        image("image1", "image/jpeg"),
        image("image2", "text/html"),
    ];
    let files = vec![
        ("image2".to_string(), b"html".to_vec()),
        ("image0".to_string(), b"jpeg".to_vec()),
    ];
    assert_eq!(
        attachments(&images, files),
        [Attachment::Image {
            name: None,
            media_type: "image/jpeg".into(),
            data: Arc::from(&b"jpeg"[..]),
        }]
    );
}

#[test]
fn a_prompt_the_server_handed_on_brings_its_images_along() {
    use base64::Engine;
    let action = Action::Prompt {
        session: "local-1".into(),
        text: "look".into(),
        images: vec![Image {
            name: Some("a.jpg".into()),
            media_type: "image/jpeg".into(),
            field: "image0".into(),
            data: Some(base64::engine::general_purpose::STANDARD.encode(b"jpeg")),
        }],
    };
    assert_eq!(
        carried(&action),
        [Attachment::Image {
            name: Some("a.jpg".into()),
            media_type: "image/jpeg".into(),
            data: Arc::from(&b"jpeg"[..]),
        }]
    );
    assert!(
        carried(&Action::Stop {
            session: "local-1".into()
        })
        .is_empty()
    );
}

mod carried {
    use ide_companion::{
        ALIVE_PREFIX, COMMAND_FIELD, COMMAND_TYPE, Forwarded, Outcome, RECEIPT_FIELD, Receipt, SEEN_FIELD, Want,
        from_json, hint_json, receipt_record,
    };

    use super::super::*;
    use crate::testing::{Room, answer, id_of, stage};

    fn command(id: &str, sent: f64, action: Action) -> Command {
        Command {
            id: id.into(),
            sent,
            action,
        }
    }

    fn stop(session: &str) -> Action {
        Action::Stop {
            session: session.into(),
        }
    }

    /// The outcome of the receipt the Mac wrote for command `id`.
    fn receipt(fake: &crate::store::fake::Fake, id: &str) -> Option<Outcome> {
        let fields = fake.saved(&receipt_record(id))?;
        let (key, value) = fields.first()?;
        assert_eq!(key, RECEIPT_FIELD);
        from_json::<Receipt>(value.text()?).map(|receipt| receipt.outcome)
    }

    fn queries(fake: &crate::store::fake::Fake) -> usize {
        (fake.calls().iter())
            .filter(|call| call.op == "query" && call.kind == COMMAND_TYPE)
            .count()
    }

    #[test]
    fn a_push_about_a_command_or_a_presence_reads_the_commands_once_at_a_time() {
        let stage = stage(Vec::new());
        let (cx, fake) = stage.linked("mac");
        pushed("thread-mac-1-2");
        assert_eq!(queries(&fake), 0);
        pushed("cmd-1");
        assert_eq!(queries(&fake), 1);
        pushed(&format!("{HERE_PREFIX}phone"));
        assert_eq!(queries(&fake), 1, "a second read waits for the first");
        read_done(&cx);
        assert_eq!(queries(&fake), 2, "and follows it");
        read_done(&cx);
        assert_eq!(queries(&fake), 2);
        fake.refuse(Some("offline"));
        read_done(&cx);
        read(&cx);
        assert_eq!(queries(&fake), 3, "a failed read leaves the next to the poll");
    }

    #[test]
    fn a_presence_record_says_when_its_iphone_was_in_front_and_what_it_sent() {
        let sent = command("a", 5.0, stop("mac-1-2"));
        let fields = vec![
            (SEEN_FIELD.to_owned(), Value::Number(7.0)),
            (
                COMMAND_FIELD.to_owned(),
                Value::Text(hint_json(std::slice::from_ref(&sent))),
            ),
        ];
        assert_eq!(
            presence_of("here-a", &fields),
            ("here-a".to_owned(), Some(7.0), vec![sent])
        );
        assert_eq!(presence_of("here-b", &[]), ("here-b".to_owned(), None, Vec::new()));
    }

    #[test]
    fn a_command_for_this_mac_is_answered_and_deleted_once_and_one_for_another_left() {
        let stage = stage(Vec::new());
        let (cx, fake) = stage.linked("mac");
        assert!(!in_front(&cx));
        let now = millis_now();
        let mine = command("mine", now, stop("mac-1-2"));
        let late = command("late", now - COMMAND_LIFETIME_MS - 1_000.0, stop("mac-1-2"));
        let other = command("other", now, stop("else-1-2"));
        let commands = vec![
            (mine.record(), Some(mine.clone())),
            (late.record(), Some(late.clone())),
            (other.record(), Some(other.clone())),
            ("cmd-unreadable".to_owned(), None),
        ];
        carry_out(&cx, commands);
        let gone = t("Den Thread gibt es auf dem Mac nicht mehr.");
        assert_eq!(receipt(&fake, "mine"), Some(Outcome::Refused(gone.into())));
        assert_eq!(
            receipt(&fake, "late"),
            Some(Outcome::Refused(t("Der Befehl kam zu spät auf dem Mac an.").into()))
        );
        assert_eq!(receipt(&fake, "other"), None);
        assert_eq!(fake.names("delete"), [mine.record(), late.record()]);
        assert!(in_front(&cx), "a command says the iPhone is in front");
        assert!(
            fake.saved("mac-mac").is_some(),
            "which has the workspaces written at once"
        );
        let calls = fake.calls().len();
        carry_out(&cx, vec![(mine.record(), Some(mine))]);
        assert_eq!(fake.calls().len(), calls, "each runs once");
    }

    #[test]
    fn commands_sent_before_the_launch_look_for_an_earlier_answer_first() {
        let stage = stage(Vec::new());
        let (cx, fake) = stage.linked("mac");
        let now = millis_now();
        cx.commands.launched.set(now);
        let before = command("before", now - 1_000.0, stop("mac-1-2"));
        carry_out_queried(&cx, vec![(before.record(), Some(before.clone()))]);
        assert_eq!(fake.names("fetch"), [receipt_record("before")]);
        assert!(fake.names("delete").is_empty() && receipt(&fake, "before").is_none());
        let after = command("after", now + COMMAND_AHEAD_MS + 1.0, stop("mac-1-2"));
        cx.commands.launched.set(now - 2.0 * COMMAND_AHEAD_MS);
        carry_out_queried(&cx, vec![(after.record(), Some(after.clone()))]);
        assert_eq!(fake.names("delete"), [after.record()]);
        assert_eq!(fake.names("fetch").len(), 1);
    }

    #[test]
    fn a_prompts_images_are_read_from_its_record_before_it_is_carried_out() {
        let stage = stage(Vec::new());
        let (cx, fake) = stage.linked("mac");
        let image = Image {
            name: None,
            media_type: "image/png".into(),
            field: "image0".into(),
            data: None,
        };
        let prompt = command(
            "p",
            millis_now(),
            Action::Prompt {
                session: "mac-1-2".into(),
                text: "look".into(),
                images: vec![image],
            },
        );
        fake.holds(
            COMMAND_TYPE,
            &prompt.record(),
            vec![("image0".to_owned(), Value::Number(1.0))],
        );
        carry_out(&cx, vec![(prompt.record(), Some(prompt.clone()))]);
        assert_eq!(fake.names("fetch"), [prompt.record()]);
        assert!(fake.names("delete").is_empty(), "the record goes once the prompt went");
    }

    #[test]
    fn this_mac_says_it_answers_and_reads_the_iphones_presence_between_queries() {
        let stage = stage(Vec::new());
        let (cx, fake) = stage.linked("mac");
        alive(&cx, 12.0);
        assert_eq!(
            fake.saved(&format!("{ALIVE_PREFIX}mac")),
            Some(vec![(SEEN_FIELD.to_owned(), Value::Number(12.0))])
        );
        hints(&cx);
        assert!(fake.names("fetch").is_empty(), "no iPhone known yet");
        cx.commands.here.borrow_mut().push("here-phone".to_owned());
        let hinted = command("hinted", millis_now(), stop("mac-1-2"));
        let fields = vec![
            (SEEN_FIELD.to_owned(), Value::Number(millis_now())),
            (COMMAND_FIELD.to_owned(), Value::Text(hint_json(&[hinted]))),
        ];
        fake.holds(COMMAND_TYPE, "here-phone", fields);
        hints(&cx);
        hints(&cx);
        assert_eq!(fake.names("fetch"), ["here-phone"], "one read at a time");
    }

    #[test]
    fn the_poll_reads_the_commands_and_says_the_mac_answers_while_an_iphone_is_in_front() {
        let stage = stage(Vec::new());
        let (cx, fake) = stage.linked("mac");
        cx.commands.tick.set(3);
        poll(Back, 2);
        assert!(fake.calls().is_empty(), "a round that is over does nothing");
        poll(Back, 3);
        assert_eq!(queries(&fake), 1);
        assert!(fake.saved("mac-mac").is_some(), "the poll renews the workspaces");
        assert!(fake.saved(&format!("{ALIVE_PREFIX}mac")).is_none());
        cx.commands.seen.set(millis_now());
        read_done(&cx);
        poll(Back, 3);
        assert!(fake.saved(&format!("{ALIVE_PREFIX}mac")).is_some());
        let unlinked = Rc::new(State::default());
        unlinked.commands.tick.set(1);
        unlinked.commands.polling.set(true);
        stage.hand_out(&unlinked);
        poll(Back, 1);
        assert!(!unlinked.commands.polling.get(), "without the link the poll ends");
    }

    /// How `action` ended when carried out here.
    fn carried(cx: &State, action: Action) -> Option<Outcome> {
        let (sent, got) = answer();
        execute(cx, "mac", &action, Vec::new(), sent);
        got.try_recv().ok().map(|forwarded| forwarded.outcome)
    }

    fn refused(why: &str) -> Option<Outcome> {
        Some(Outcome::Refused(why.to_owned()))
    }

    #[test]
    fn a_command_about_a_thread_this_mac_lacks_is_refused() {
        let stage = stage(Vec::new());
        let (cx, _) = stage.linked("mac");
        let gone = refused(t("Den Thread gibt es auf dem Mac nicht mehr."));
        let session = || "mac-1-2".to_owned();
        let prompt = Action::Prompt {
            session: session(),
            text: "go".into(),
            images: Vec::new(),
        };
        assert_eq!(carried(&cx, prompt), gone);
        assert_eq!(carried(&cx, stop(&session())), gone);
        let task = Action::StopTask {
            session: session(),
            task: "t".into(),
        };
        assert_eq!(carried(&cx, task), gone);
        let configure = Action::Configure {
            session: session(),
            model: Some("m".into()),
            effort: None,
        };
        assert_eq!(carried(&cx, configure), gone);
        let reply = Action::Answer {
            session: session(),
            entry: 1,
            token: "t".into(),
            choice: "allow".into(),
            text: None,
            answers: Vec::new(),
        };
        assert_eq!(carried(&cx, reply), gone);
        assert_eq!(carried(&cx, Action::Close { session: session() }), Some(Outcome::Done));
        let watch = Action::Watch {
            sessions: vec![session()],
        };
        assert_eq!(carried(&cx, watch), None, "a watch is not answered");
        #[cfg(feature = "checkpoints")]
        {
            let restore = Action::Restore {
                session: session(),
                checkpoint: "1".into(),
                head: "h".into(),
            };
            assert_eq!(carried(&cx, restore), gone);
        }
    }

    #[test]
    fn a_command_about_a_workspace_or_terminal_this_mac_lacks_is_refused() {
        let stage = stage(Vec::new());
        let (cx, _) = stage.linked("mac");
        let workspace = || "mac-1".to_owned();
        let new_thread = Action::NewThread {
            workspace: workspace(),
            agent: "claude".into(),
            prompt: None,
        };
        assert_eq!(carried(&cx, new_thread), refused(no_workspace()));
        let commit = Action::Commit {
            workspace: workspace(),
            message: "m".into(),
            head: "h".into(),
        };
        assert_eq!(carried(&cx, commit), refused(no_workspace()));
        let push = Action::Push {
            workspace: workspace(),
            head: "h".into(),
        };
        assert_eq!(carried(&cx, push), refused(no_workspace()));
        let terminal_gone = refused(t("Das Terminal ist auf dem Mac nicht mehr offen."));
        let interrupt = Action::Interrupt {
            session: "mac-1-2".into(),
        };
        assert_eq!(carried(&cx, interrupt), terminal_gone);
        let line = Action::TypeLine {
            session: "mac-1-2".into(),
            text: "ls".into(),
            running: None,
        };
        assert_eq!(carried(&cx, line), terminal_gone);
        let terminal = Action::NewTerminal {
            workspace: workspace(),
            command: None,
        };
        assert_eq!(carried(&cx, terminal), refused(no_workspace()));
        let create = Action::CreateFile {
            workspace: workspace(),
            path: "a".into(),
            text: "a".into(),
        };
        assert_eq!(carried(&cx, create), refused(no_workspace()));
        let save = Action::SaveFile {
            workspace: workspace(),
            path: "a".into(),
            text: "a".into(),
            revision: "r".into(),
        };
        assert_eq!(carried(&cx, save), refused(no_workspace()));
        let fetch = Action::Fetch(Want::Git { workspace: workspace() });
        assert_eq!(carried(&cx, fetch), refused(no_workspace()));
        let rerun = Action::RerunCi {
            workspace: workspace(),
            run: "r".into(),
        };
        assert_eq!(carried(&cx, rerun), refused(t("Das kann diese App auf dem Mac nicht.")));
    }

    #[test]
    fn a_closed_terminal_tab_goes_and_threads_start_only_where_the_user_trusts() {
        let stage = stage(vec![
            Room::new(1, None).terminal(7, "zsh", None),
            Room::new(2, None).untrusted(),
        ]);
        let (cx, _) = stage.linked("mac");
        let (first, second) = (id_of(&cx, "mac", 1), id_of(&cx, "mac", 2));
        assert_eq!(find_workspace(&cx, "mac", &second).map(|w| w.id().get()), Some(2));
        assert!(find_workspace(&cx, "mac", "mac-3").is_none());
        let (sent, got) = answer();
        let close = Action::Close {
            session: format!("{first}-7"),
        };
        execute(&cx, "mac", &close, Vec::new(), sent);
        assert_eq!(got.try_recv().ok().map(|f| f.outcome), Some(Outcome::Done));
        assert_eq!(stage.heard(), ["close 1 7"]);
        let untrusted = find_workspace(&cx, "mac", &second).unwrap();
        assert!(!runs(untrusted));
        let (sent, got) = answer();
        let new_thread = Action::NewThread {
            workspace: second.clone(),
            agent: "claude".into(),
            prompt: Some("go".into()),
        };
        execute(&cx, "mac", &new_thread, Vec::new(), sent);
        assert_eq!(got.try_recv().ok(), Some(Forwarded::refused(not_trusted())));
        stage.runs_untrusted();
        assert!(runs(untrusted));
    }

    #[test]
    fn a_presence_naming_the_threads_an_iphone_shows_has_them_written() {
        let stage = stage(Vec::new());
        let (cx, _) = stage.linked("mac");
        let now = millis_now();
        let watch = command(
            "w",
            now,
            Action::Watch {
                sessions: vec!["mac-1-2".into(), "else-1-2".into()],
            },
        );
        assert_eq!(want(&cx), crate::viewers::Want::Nothing);
        take_presence(&cx, vec![("here-phone".to_owned(), Some(now), vec![watch])]);
        let wanted = want(&cx);
        assert!(wanted.includes("mac-1-2") && !wanted.includes("else-1-2"));
        take_presence(
            &State::default(),
            vec![("here-phone".to_owned(), Some(now), Vec::new())],
        );
    }
}
