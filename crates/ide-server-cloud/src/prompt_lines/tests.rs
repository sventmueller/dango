use ide_companion::Device;
use ide_core::clock::now_ms_f64 as now_ms;
use ide_server_agents::testing::start_claude;
use ide_thread::actor::Actor;
use ide_thread::{EntryKind, Lane, ThreadId, UserMessage};

use super::*;
use crate::commands;
use crate::companion::Prompted;
use crate::run_once::Begun;
use crate::testing::{Server, identity};

fn prompt(id: &str, session: &str, text: &str) -> Command {
    Command {
        id: id.into(),
        sent: now_ms(),
        action: Action::Prompt {
            session: session.into(),
            text: text.into(),
            images: Vec::new(),
        },
        spoken: false,
    }
}

fn direct(hub: &Server, command: &Command) -> ide_companion::Answered {
    crate::direct::carry_out_now(hub, command, Actor::of(ide_thread::actor::PHONE))
}

/// Records command `command` as taken with an outcome that stayed unclear.
fn unclear(hub: &Server, command: &Command) {
    let once = hub.companion().once();
    if !once.taken(&command.id) {
        once.begin(&command.id, (command.sent, now_ms()), crate::run_once::Sort::Lasting);
    }
    once.end(&command.id, &commands::unknown());
}

#[test]
fn an_unclear_prompt_is_found_in_its_thread_waits_for_its_turn_or_runs_now() {
    let dir = ide_core::testing::Scratch::new("server-reconcile");
    let hub = Server::new();
    hub.companion().set_identity(identity(Device::Mac));
    let ids = identity(Device::Mac).ids();
    let session = ids.agent(start_claude(hub.agents(), dir.path()));

    let absent = prompt("c-absent", &session, "never arrived");
    unclear(&hub, &absent);
    assert_eq!(
        reconcile(&hub, &ids, &absent.id, &absent.action),
        Reconciled::Absent,
        "taken but never noted, it never went (F8)"
    );
    hub.companion()
        .once()
        .note_matching(&absent.id, shown_before(0))
        .expect("noted");
    assert_eq!(
        reconcile(&hub, &ids, &absent.id, &absent.action),
        Reconciled::Unknown,
        "noted in a run before, a resumed session's live thread lacks that run's lines and proves nothing"
    );
    let agents = ide_server_agents::sessions::running(hub.agents()).expect("the agents answer");
    noting(
        &hub,
        &ids,
        &agents,
        (&absent.id, &absent.action, &[]),
        commands::unknown,
    );
    assert_eq!(reconcile(&hub, &ids, &absent.id, &absent.action), Reconciled::Absent);
    assert_eq!(
        again(&hub, &ids, &absent, commands::unknown()),
        Again::Run,
        "it runs now"
    );
    assert_eq!(
        hub.companion()
            .once()
            .begin(&absent.id, (absent.sent, now_ms()), crate::run_once::Sort::Lasting),
        Begun::Running
    );
    hub.companion().once().drop_it(&absent.id);

    let sent = prompt("c-sent", &session, "went out");
    assert_eq!(direct(&hub, &sent).outcome, ide_companion::Outcome::Done);
    let agents = ide_server_agents::sessions::running(hub.agents()).expect("the agents answer");
    let view = crate::threads::thread_view(&hub, &ids, &agents[0]);
    let named: Vec<_> = user_lines(&view).map(|line| line.command.as_deref()).collect();
    assert_eq!(named, [Some("c-sent")], "the line names its command");
    ide_core::testing::eventually(std::time::Duration::from_secs(30), "the agent took it", || {
        !hub.agents().holds_prompt(&sent.id)
    });
    unclear(&hub, &sent);
    assert_eq!(reconcile(&hub, &ids, &sent.id, &sent.action), Reconciled::Arrived);
    assert_eq!(
        again(&hub, &ids, &sent, commands::unknown()),
        Again::Answer(Box::new(Handled::Done))
    );
    assert_eq!(
        hub.companion()
            .once()
            .begin(&sent.id, (sent.sent, now_ms()), crate::run_once::Sort::Lasting),
        Begun::Ended(Box::new(Handled::Done), false),
        "the resolved outcome is kept"
    );

    let waiting = prompt("c-waiting", &session, "behind the running turn");
    unclear(&hub, &waiting);
    let agents = ide_server_agents::sessions::running(hub.agents()).expect("the agents answer");
    noting(
        &hub,
        &ids,
        &agents,
        (&waiting.id, &waiting.action, &[]),
        commands::unknown,
    );
    assert_eq!(
        reconcile(&hub, &ids, &waiting.id, &waiting.action),
        Reconciled::Busy,
        "the turn of the prompt before still runs"
    );
    assert!(matches!(
        again(&hub, &ids, &waiting, commands::unknown()),
        Again::Answer(handled) if matches!(*handled, Handled::Unclear(_))
    ));
    let elsewhere = prompt("c-gone", &ids.agent(999), "to no session");
    assert_eq!(
        reconcile(&hub, &ids, &elsewhere.id, &elsewhere.action),
        Reconciled::Unknown,
        "a session that does not run, without a transcript to read, proves nothing missing (C4, F6)"
    );
}

#[test]
fn after_a_restart_only_one_new_line_with_its_text_counts_as_arrived() {
    let dir = ide_core::testing::Scratch::new("server-reconcile-text");
    let hub = Server::new();
    hub.companion().set_identity(identity(Device::Mac));
    let ids = identity(Device::Mac).ids();
    let number = start_claude(hub.agents(), dir.path());
    let session = ids.agent(number);
    // A line whose command the server no longer names, as after a restart.
    let send = SessionCommand::Send(ide_session::Prompt::new("same words"));
    assert!(matches!(
        ide_server_agents::sessions::command(hub.agents(), number, send),
        Some(SessionReply::Sent(Ok(_)))
    ));

    let unknown = prompt("c-unknown", &session, "same words");
    unclear(&hub, &unknown);
    let unbased = Noted {
        print: Some(ide_server_agents::agents::print_of("same words", &[])),
        ..Noted::default()
    };
    hub.companion()
        .once()
        .note_matching(&unknown.id, unbased)
        .expect("noted");
    assert_eq!(
        reconcile(&hub, &ids, &unknown.id, &unknown.action),
        Reconciled::Ambiguous,
        "how many lines had the text before is not known"
    );
    assert!(matches!(
        again(&hub, &ids, &unknown, commands::unknown()),
        Again::Answer(handled) if matches!(*handled, Handled::Unclear(_))
    ));

    let counted = prompt("c-counted", &session, "same words");
    unclear(&hub, &counted);
    hub.companion()
        .once()
        .note_matching(&counted.id, shown_before(0))
        .expect("noted");
    assert_eq!(reconcile(&hub, &ids, &counted.id, &counted.action), Reconciled::Arrived);

    let earlier = prompt("c-earlier", &session, "same words");
    unclear(&hub, &earlier);
    hub.companion()
        .once()
        .note_matching(&earlier.id, shown_before(1))
        .expect("noted");
    assert_eq!(
        reconcile(&hub, &ids, &earlier.id, &earlier.action),
        Reconciled::Busy,
        "the line was there before it; the turn still runs"
    );
}

/// Noted as a prompt noted before its print was kept, with `count` lines that showed as it.
fn shown_before(count: usize) -> Noted {
    Noted {
        shown: Some(count),
        ..Noted::default()
    }
}

fn image(data: &[u8]) -> Attachment {
    Attachment::Image {
        name: None,
        media_type: "image/png".into(),
        data: std::sync::Arc::from(data.to_vec()),
    }
}

/// A thread of the user messages `messages`, each its text and images, with the view the iPhone gets of it.
fn sent(messages: &[(&str, &[Attachment])]) -> (Thread, ThreadView) {
    let mut thread = Thread::new(ThreadId::from("t"), "claude", "/tmp");
    for (at, (text, attachments)) in messages.iter().enumerate() {
        let entry = EntryKind::UserMessage(UserMessage {
            text: (*text).into(),
            attachments: attachments.to_vec(),
            message_id: None,
            actor: None,
        });
        thread.apply(ide_thread::Update::Put {
            lane: Lane::Main,
            key: Some(format!("u{at}")),
            at: std::time::SystemTime::UNIX_EPOCH,
            entry,
        });
    }
    let view = crate::view::view("s", "w", &thread);
    (thread, view)
}

fn thread(texts: &[(Role, &str)]) -> ThreadView {
    let lines = (texts.iter().enumerate())
        .map(|(at, (role, text))| ide_companion::Line {
            id: at as u64,
            role: *role,
            text: (*text).into(),
            tool: None,
            streaming: false,
            command: None,
            pictures: 0,
            below: Vec::new(),
        })
        .collect();
    ThreadView {
        lines,
        ..ThreadView::default()
    }
}

#[test]
fn two_new_lines_with_its_text_leave_a_prompt_unclear() {
    let two = thread(&[
        (Role::User, "same words"),
        (Role::Agent, "done"),
        (Role::User, "same words"),
        (Role::User, "other words"),
    ]);
    assert_eq!(by_text(&two, "same words", Some(0)), Some(Reconciled::Ambiguous));
    assert_eq!(by_text(&two, "same words", Some(1)), Some(Reconciled::Arrived));
    assert_eq!(by_text(&two, "same words", Some(2)), None, "no new line");
    assert_eq!(by_text(&two, "same words", None), Some(Reconciled::Ambiguous));
    assert_eq!(by_text(&two, "never sent", None), None);
    let three = thread(&[(Role::User, "same words"); 3]);
    assert_eq!(by_text(&three, "same words", Some(0)), Some(Reconciled::Ambiguous));
}

#[test]
fn a_stopped_tab_proves_a_prompt_missing_only_from_its_whole_transcript() {
    let (thread, view) = sent(&[("fix it", &[])]);
    let whole = Some((&thread, &view));
    assert_eq!(
        judged(None, "fix it", &shown_before(1)),
        Reconciled::Unknown,
        "no transcript proves nothing (C4)"
    );
    assert_eq!(
        judged(whole, "fix it", &shown_before(1)),
        Reconciled::Absent,
        "no new line: it never arrived"
    );
    assert_eq!(
        judged(whole, "fix it", &shown_before(0)),
        Reconciled::Arrived,
        "one new line is its line (F6)"
    );
    assert_eq!(judged(whole, "other", &Noted::default()), Reconciled::Absent);
    assert_eq!(judged(whole, "fix it", &Noted::default()), Reconciled::Ambiguous);
}

#[test]
fn a_line_is_claimed_by_its_text_with_its_images_and_two_candidates_leave_it_open() {
    let prompted = Prompted::default();
    let (empty, _) = sent(&[]);
    let print = ide_server_agents::agents::print_of("look", &[image(b"a")]);
    prompted.note("c-image", 7, &print, &empty);
    let (thread, mut other_image) = sent(&[("look", &[])]);
    prompted.name_lines(7, &thread, &mut other_image);
    assert_eq!(
        other_image.lines[0].command, None,
        "the same text without its image is another prompt (C20)"
    );
    let (thread, mut both) = sent(&[("look", &[image(b"a")]), ("look", &[image(b"a")])]);
    prompted.name_lines(7, &thread, &mut both);
    assert!(
        both.lines.iter().all(|line| line.command.is_none()),
        "two lines could be it, so neither is claimed"
    );
    let (thread, mut one) = sent(&[("look", &[image(b"a")])]);
    prompted.name_lines(7, &thread, &mut one);
    assert_eq!(one.lines[0].command.as_deref(), Some("c-image"));
    let shown = print_of(&Action::Prompt {
        session: "s".into(),
        text: " look ".into(),
        images: vec![ide_companion::Image {
            name: None,
            field: "image0".into(),
            media_type: "image/png".into(),
            data: None,
        }],
    });
    assert_eq!(shown.as_deref(), Some(one.lines[0].text.as_str()));
}

#[test]
fn prompts_with_the_same_text_take_their_lines_in_the_order_they_went() {
    let prompted = Prompted::default();
    let (empty, _) = sent(&[]);
    for command in ["c-first", "c-second"] {
        prompted.note(command, 7, "go on", &empty);
    }
    let named = |lines: usize| {
        let (thread, mut view) = sent(&vec![("go on", &[][..]); lines]);
        prompted.name_lines(7, &thread, &mut view);
        view.lines.into_iter().map(|line| line.command).collect::<Vec<_>>()
    };
    assert_eq!(named(3), [None, None, None], "one is somebody else's");
    assert_eq!(named(1), [Some("c-first".into())]);
    assert!(prompted.knows("c-second"), "it still waits");
    let both = [Some("c-first".into()), Some("c-second".into())];
    assert_eq!(named(2), both);
}

#[test]
fn two_prompts_of_the_same_text_and_image_count_are_told_apart_by_their_images() {
    let prompted = Prompted::default();
    let (empty, _) = sent(&[]);
    let red = ide_server_agents::agents::print_of("which is better?", &[image(b"red")]);
    let blue = ide_server_agents::agents::print_of("which is better?", &[image(b"blue")]);
    prompted.note("c-red", 7, &red, &empty);
    prompted.note("c-blue", 7, &blue, &empty);
    let (thread, mut view) = sent(&[("which is better?", &[image(b"blue")])]);
    prompted.name_lines(7, &thread, &mut view);
    assert_eq!(
        view.lines[0].command.as_deref(),
        Some("c-blue"),
        "the line with the blue image is the blue prompt's, though it shows as the red one's too"
    );

    // As after a restart, only what the once entry kept tells them apart.
    let noted = |print: &str| Noted {
        shown: Some(0),
        print: Some(print.to_owned()),
        printed: Some(0),
        promised: true,
    };
    let shown = view.lines[0].text.clone();
    assert_eq!(
        counted(&thread, &view, &shown, &noted(&blue)),
        Some(Reconciled::Arrived)
    );
    assert_eq!(
        counted(&thread, &view, &shown, &noted(&red)),
        Some(Reconciled::Ambiguous),
        "a line that only shows as it might be it, read back otherwise, so it does not run again"
    );
    let after_blue = Noted {
        shown: Some(1),
        ..noted(&red)
    };
    assert_eq!(
        counted(&thread, &view, &shown, &after_blue),
        None,
        "sent after the blue one arrived, the red one did not arrive"
    );
    assert_eq!(judged(Some((&thread, &view)), &shown, &after_blue), Reconciled::Absent);
    let (twice, twice_view) = sent(&[
        ("which is better?", &[image(b"blue")]),
        ("which is better?", &[image(b"blue")]),
    ]);
    assert_eq!(
        counted(&twice, &twice_view, &shown, &noted(&blue)),
        Some(Reconciled::Ambiguous)
    );
}

#[test]
fn a_new_thread_without_a_tab_runs_again_only_where_its_note_proves_it_did_nothing() {
    let hub = Server::new();
    let ids = identity(Device::Mac).ids();
    let new = |id: &str| Command {
        action: Action::NewThread {
            workspace: "w".into(),
            agent: "claude".into(),
            prompt: Some("go".into()),
            images: Vec::new(),
        },
        ..prompt(id, "", "")
    };
    let cut = new("n-cut");
    unclear(&hub, &cut);
    assert_eq!(
        again(&hub, &ids, &cut, commands::unknown()),
        Again::Run,
        "it never opened"
    );

    let went = new("n-went");
    unclear(&hub, &went);
    (hub.companion().once())
        .note_matching(&went.id, shown_before(0))
        .expect("noted");
    let answer = Again::Answer(Box::new(commands::unknown()));
    assert_eq!(
        again(&hub, &ids, &went, commands::unknown()),
        answer,
        "its prompt went and its tab is gone since"
    );

    let dir = ide_core::testing::Scratch::new("server-again-damaged");
    let file = dir.path().join("server-commands.json");
    std::fs::write(&file, b"{not json").expect("damaged");
    let hub = Server::new();
    hub.companion().once().keep_in(file, now_ms());
    let lost = new("n-lost");
    let begun = (hub.companion().once()).begin(&lost.id, (lost.sent, now_ms()), crate::run_once::Sort::Lasting);
    assert_eq!(begun, Begun::Ended(Box::new(commands::unknown()), false));
    assert_eq!(
        again(&hub, &ids, &lost, commands::unknown()),
        answer,
        "it may have run before the journal was damaged"
    );
}
