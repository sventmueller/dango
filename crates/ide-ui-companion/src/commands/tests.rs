use super::*;
use crate::state::private;

#[test]
fn this_mac_seals_once_an_iphone_did() {
    let cx = crate::testing::unlinked();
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
fn only_commands_sent_around_or_before_the_launch_and_not_done_look_for_an_earlier_answer() {
    let command = |id: &str, sent: f64, session: &str| {
        let command = Command {
            id: id.into(),
            sent,
            action: Action::Stop {
                session: session.into(),
            },
            spoken: false,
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
    let mut ran = ran::Ran::default();
    let taken = commands[3].1.clone().unwrap();
    assert_eq!(ran.begin(&taken, launched), ran::Begun::New);
    assert_eq!(
        earlier(&commands, "mac", &ran, launched),
        [receipt_record("before"), receipt_record("ahead")]
    );
}

mod carried {
    use ide_companion::{
        ALIVE_PREFIX, COMMAND_FIELD, COMMAND_TYPE, Forwarded, Image, Outcome, RECEIPT_FIELD, Receipt, SEEN_FIELD, Want,
        from_json, hint_json, receipt_record,
    };

    use std::rc::Rc;

    use super::super::*;
    use crate::taken::read_ran;
    use crate::testing::{Room, answer, id_of, stage, unlinked};

    fn command(id: &str, sent: f64, action: Action) -> Command {
        Command {
            id: id.into(),
            sent,
            action,
            spoken: false,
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

    /// The ticket of a state's `nth` read, counted from one.
    fn ticket(nth: usize) -> Ticket<()> {
        let mut reading = ide_core::reading::Reading::new(());
        for _ in 1..nth {
            let earlier = reading.begin().unwrap();
            reading.end(&earlier);
        }
        reading.begin().unwrap()
    }

    #[test]
    fn a_queried_presence_record_is_no_command_and_stays() {
        let stage = stage(Vec::new());
        let (cx, fake) = stage.linked("mac");
        let now = millis_now();
        let mine = command("mine", now, stop("mac-1-2"));
        let watch = command(
            "watch",
            now,
            Action::Watch {
                sessions: vec!["mac-1-2".into()],
            },
        );
        let field = |text: String| vec![(COMMAND_FIELD.to_owned(), Value::Text(text))];
        let records = vec![
            (format!("{HERE_PREFIX}phone"), field(hint_json(&[mine.clone(), watch]))),
            (mine.record(), field(ide_companion::to_json(&mine))),
        ];
        carry_out(&cx, queried(records));
        assert_eq!(
            fake.names("delete"),
            [mine.record()],
            "the presence record is the iPhone's"
        );
    }

    #[test]
    fn a_push_about_a_command_or_a_presence_reads_the_commands_once_at_a_time() {
        let stage = stage(Vec::new());
        let (cx, fake) = stage.linked("mac");
        pushed(&cx, "thread-mac-1-2");
        assert_eq!(queries(&fake), 0);
        pushed(&cx, "cmd-1");
        assert_eq!(queries(&fake), 1);
        pushed(&cx, &format!("{HERE_PREFIX}phone"));
        assert_eq!(queries(&fake), 1, "a second read waits for the first");
        read_done(&cx, &ticket(1));
        assert_eq!(queries(&fake), 2, "and follows it");
        read_done(&cx, &ticket(2));
        assert_eq!(queries(&fake), 2);
        fake.refuse(Some((3, "offline")));
        read(&cx);
        read_done(&cx, &ticket(3));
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
        assert!(!cx.commands.in_front());
        let now = millis_now();
        let mine = command("mine", now, stop("mac-1-2"));
        let late = command(
            "late",
            now - ide_companion::COMMAND_LIFETIME_MS - 1_000.0,
            stop("mac-1-2"),
        );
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
        assert!(cx.commands.in_front(), "a command says the iPhone is in front");
        assert!(
            fake.saved("mac-mac").is_some(),
            "which has the workspaces written at once"
        );
        let calls = fake.calls().len();
        carry_out(&cx, vec![(mine.record(), Some(mine))]);
        assert_eq!(fake.calls().len(), calls, "each runs once");
    }

    #[test]
    fn a_lasting_command_runs_only_once_the_commands_file_says_it_runs() {
        let stage = stage(Vec::new());
        let (cx, fake) = stage.linked("mac");
        let dir = ide_core::testing::scratch("ran-first");
        keep_ran_in(&cx, read_ran(dir.path(), 1));
        cx.commands.keeps_at_once.set(false);
        let now = millis_now();
        let stopped = command("stop", now, stop("mac-1-2"));
        carry_out(&cx, vec![(stopped.record(), Some(stopped.clone()))]);
        assert_eq!(receipt(&fake, "stop"), None, "not carried out before it is kept (C17)");
        assert!(fake.names("delete").is_empty(), "its record stays until it ran");
        assert!(
            cx.commands.ran.borrow().taken("stop"),
            "taken, so a read meanwhile does not run it twice"
        );
    }

    #[test]
    fn a_lasting_command_waits_in_icloud_until_the_commands_file_is_known() {
        let stage = stage(Vec::new());
        let (cx, fake) = stage.linked("mac");
        cx.commands.ran.borrow_mut().forget_file();
        let now = millis_now();
        let stopped = command("early", now, stop("mac-1-2"));
        carry_out(&cx, vec![(stopped.record(), Some(stopped.clone()))]);
        assert_eq!(
            receipt(&fake, "early"),
            None,
            "not run without a file to keep it in (C17)"
        );
        assert!(fake.names("delete").is_empty(), "its record stays for a later read");
        assert!(!cx.commands.ran.borrow().taken("early"), "so that read takes it anew");
        let dir = ide_core::testing::scratch("ran-later");
        keep_ran_in(&cx, read_ran(dir.path(), 1));
        carry_out(&cx, vec![(stopped.record(), Some(stopped.clone()))]);
        assert!(receipt(&fake, "early").is_some(), "carried out once the file is known");
    }

    #[test]
    fn a_lasting_command_waits_while_the_commands_file_cannot_be_read() {
        let stage = stage(Vec::new());
        let (cx, fake) = stage.linked("mac");
        let dir = ide_core::testing::scratch("ran-unreadable");
        cx.commands.ran.borrow_mut().forget_file();
        std::fs::create_dir_all(ran::file_in(dir.path(), 1)).unwrap();
        keep_ran_in(&cx, read_ran(dir.path(), 1));
        let stopped = command("blind", millis_now(), stop("mac-1-2"));
        carry_out(&cx, vec![(stopped.record(), Some(stopped.clone()))]);
        assert_eq!(receipt(&fake, "blind"), None);
        assert!(fake.names("delete").is_empty(), "its record stays for a later read");
        assert!(ran::file_in(dir.path(), 1).is_dir(), "what is there stays");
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
    fn a_command_read_again_after_it_ended_is_answered_as_it_ended_and_its_record_deleted() {
        let stage = stage(Vec::new());
        let (cx, fake) = stage.linked("mac");
        let now = millis_now();
        let again = command("again", now, stop("mac-1-2"));
        carry_out(&cx, vec![(again.record(), Some(again.clone()))]);
        assert_eq!(fake.names("delete"), [again.record()]);
        assert_eq!(
            receipt(&fake, "again"),
            refused(t("Den Thread gibt es auf dem Mac nicht mehr."))
        );
        carry_out(&cx, vec![(again.record(), Some(again.clone()))]);
        assert_eq!(
            fake.names("delete").len(),
            1,
            "a read right after the answer waits for the record to go"
        );
        let late = Err(Failed::Unclear(Explained("late".into())));
        cx.commands.ran.borrow_mut().end("again", &late, now - 10_000.0);
        carry_out(&cx, vec![(again.record(), Some(again.clone()))]);
        assert_eq!(fake.names("delete"), [again.record(), again.record()]);
        let fields = fake.saved(&receipt_record("again")).unwrap();
        let answered = from_json::<Receipt>(fields[0].1.text().unwrap()).unwrap();
        assert_eq!(
            (answered.outcome, answered.unclear),
            (Outcome::Refused("late".into()), true)
        );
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
        let over = cx.commands.polling.borrow_mut().start().unwrap();
        let round = cx.commands.polling.borrow_mut().restart().unwrap();
        poll(cx.back(), over);
        assert!(fake.calls().is_empty(), "a round that is over does nothing");
        poll(cx.back(), round);
        assert_eq!(queries(&fake), 1);
        assert!(fake.saved("mac-mac").is_some(), "the poll renews the workspaces");
        assert!(fake.saved(&format!("{ALIVE_PREFIX}mac")).is_none());
        cx.commands.seen.set(millis_now());
        read_done(&cx, &ticket(1));
        poll(cx.back(), round);
        assert!(fake.saved(&format!("{ALIVE_PREFIX}mac")).is_some());
        let unlinked = unlinked();
        let round = unlinked.commands.polling.borrow_mut().start().unwrap();
        stage.hand_out(&unlinked);
        poll(unlinked.back(), round);
        assert!(
            !unlinked.commands.polling.borrow().is_current(round),
            "without the link the poll ends"
        );
    }

    fn carried(cx: &Rc<State>, action: Action) -> Option<Outcome> {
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
            images: Vec::new(),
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
        let keys = Action::TypeKeys {
            session: "mac-1-2".into(),
            keys: vec![ide_companion::TypedKey::Up],
            running: None,
        };
        assert_eq!(carried(&cx, keys), terminal_gone);
        let text = Action::TypeText {
            session: "mac-1-2".into(),
            text: "a\nb".into(),
            enter: true,
            running: None,
        };
        assert_eq!(carried(&cx, text), terminal_gone);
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
            images: Vec::new(),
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
        assert_eq!(cx.commands.want(), ide_companion::viewers::Want::Nothing);
        take_presence(&cx, vec![("here-phone".to_owned(), Some(now), vec![watch])]);
        let wanted = cx.commands.want();
        assert!(wanted.includes("mac-1-2") && !wanted.includes("else-1-2"));
        take_presence(&unlinked(), vec![("here-phone".to_owned(), Some(now), Vec::new())]);
    }
}

#[test]
fn a_command_the_server_handed_on_is_carried_out_with_this_apps_ids() {
    let stage = crate::testing::stage(Vec::new());
    let (cx, _) = stage.linked("mac");
    let (sent, got) = std::sync::mpsc::channel();
    let unknown = sent.clone();
    carry_out_forwarded(&cx, "{\"Unknown\":{}}", None, move |answer| {
        let _ = unknown.send(answer);
    });
    assert_eq!(
        got.try_recv().ok(),
        Some(ide_companion::Forwarded::refused(t(
            "Die App auf dem Mac kennt diesen Befehl nicht."
        )))
    );
    let stop = ide_companion::to_json(&Action::Stop {
        session: format!("{LOCAL}-1-2"),
    });
    carry_out_forwarded(&cx, &stop, None, move |answer| {
        let _ = sent.send(answer);
    });
    assert_eq!(
        got.try_recv().ok(),
        Some(ide_companion::Forwarded::refused(t(
            "Den Thread gibt es auf dem Mac nicht mehr."
        )))
    );
}
