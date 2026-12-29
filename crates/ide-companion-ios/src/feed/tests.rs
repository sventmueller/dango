use super::*;
use ide_companion::prompts::Unsent;

#[test]
fn only_the_rows_that_changed_are_built_again() {
    let row = |id, text| Row::Line(line(id, Role::Agent, text));
    let old = [row(1, "a"), row(2, "b")];
    assert_eq!(
        differing(&old, &[row(1, "a"), row(2, "bc"), row(3, "d")]),
        Some(vec![1])
    );
    assert_eq!(differing(&old, &[row(1, "a")]), Some(vec![]));
    assert_eq!(differing(&[], &old), None);
    let shifted: Vec<Row> = (0..20).map(|n| row(n, "x")).collect();
    let older: Vec<Row> = (100..120).map(|n| row(n, "x")).collect();
    assert_eq!(differing(&shifted, &older), None);
}
use ide_companion::{Choice, RequestKind};

fn line(id: u64, role: Role, text: &str) -> Line {
    Line {
        id,
        role,
        text: text.into(),
        tool: None,
        streaming: false,
        command: None,
        pictures: 0,
        below: Vec::new(),
    }
}

fn tool(id: u64, step: Step) -> Line {
    Line {
        tool: Some(step),
        ..line(id, Role::Tool, "cargo test")
    }
}

fn view(lines: Vec<Line>, requests: Vec<Request>, status: Status) -> ThreadView {
    ThreadView {
        session: "s".into(),
        lines,
        requests,
        status,
        ..ThreadView::default()
    }
}

fn sending(feed: &Feed, now: f64) -> Vec<Sending> {
    feed.rows(now)
        .iter()
        .filter_map(|r| match r {
            Row::Prompt { state, .. } => Some(state.clone()),
            Row::Line(_) | Row::Tools { .. } | Row::Pictures { .. } | Row::Compacting | Row::Trimmed => None,
        })
        .collect()
}

fn sent_by(id: u64, text: &str, command: &str) -> Line {
    Line {
        command: Some(command.into()),
        ..line(id, Role::User, text)
    }
}

#[test]
fn a_prompt_shows_as_sending_until_the_mac_has_it() {
    let mut feed = Feed::default();
    feed.show(Some(view(vec![line(1, Role::User, "go")], vec![], Status::Idle)), 0.0);
    feed.prompt("c1", "go", vec![], 0.0);
    assert_eq!(sending(&feed, 1.0), [Sending::Pending]);
    assert!(feed.waits_for_mac());
    assert_eq!(
        sending(&feed, COMMAND_LIFETIME_MS + 1.0),
        [Sending::Unsent(Unsent::Expired)]
    );
    assert!(sending(&feed, COMMAND_LIFETIME_MS + 1.0)[0].recalls());
    let lines = vec![line(1, Role::User, "go"), line(2, Role::User, "go ")];
    let arrived = feed.show(Some(view(lines.clone(), vec![], Status::Running)), 1.0);
    assert!(
        arrived.commands.is_empty(),
        "someone else may have written the same, and the Mac does not have it yet"
    );
    assert_eq!(sending(&feed, 1.0), [Sending::Pending]);
    feed.hear("c1", &ide_companion::deliver::Delivery::Delivered);
    let arrived = feed.show(Some(view(lines, vec![], Status::Running)), 1.0);
    assert_eq!(arrived.commands, ["c1"]);
    assert!(sending(&feed, 1.0).is_empty());
    assert!(feed.working());
    feed.prompt("c2", "again", vec![], 0.0);
    feed.failed("c2", Sending::Failed("not stored".into()));
    assert_eq!(sending(&feed, 1.0), [Sending::Failed("not stored".into())]);
    assert!(sending(&feed, 1.0)[0].retries());
    assert!(!feed.waits_for_mac());
    feed.resending("c2");
    assert_eq!(sending(&feed, 1.0), [Sending::Pending]);
    feed.forget("c2");
    assert!(sending(&feed, 1.0).is_empty());
}

#[test]
fn a_refused_prompt_shows_its_reason_and_goes_again_as_a_new_command() {
    let mut feed = Feed::default();
    feed.show(Some(view(vec![], vec![], Status::Idle)), 0.0);
    feed.prompt("c1", "go", vec![PathBuf::from("/tmp/a.jpg")], 5.0);
    feed.failed("c1", Sending::Refused("The thread is gone.".into()));
    assert_eq!(sending(&feed, 1.0), [Sending::Refused("The thread is gone.".into())]);
    assert_eq!(
        sending(&feed, COMMAND_LIFETIME_MS + 10.0),
        [Sending::Refused("The thread is gone.".into())],
        "a refusal stays until the user acts on it"
    );
    let again = feed.sent("c1").expect("the prompt");
    assert!(again.refused);
    assert_eq!((again.text.as_str(), again.sent), ("go", 5.0));
    assert_eq!(again.images, [PathBuf::from("/tmp/a.jpg")]);
    assert_eq!(feed.sent("c2"), None);
}

#[test]
fn a_prompt_with_a_receipt_waits_for_its_line_and_then_leaves_quietly() {
    let mut feed = Feed::default();
    feed.show(Some(view(vec![], vec![], Status::Idle)), 0.0);
    feed.prompt("c1", "go", vec![], 0.0);
    feed.hear("c1", &ide_companion::deliver::Delivery::Delivered);
    assert_eq!(sending(&feed, COMMAND_LIFETIME_MS), [Sending::Pending]);
    assert!(feed.waits_for_mac());
    assert!(
        sending(&feed, COMMAND_LIFETIME_MS + 1.0).is_empty(),
        "not unanswered, the Mac has it"
    );
    feed.show(Some(view(vec![], vec![], Status::Idle)), COMMAND_LIFETIME_MS + 1.0);
    assert!(!feed.waits_for_mac());
}

#[test]
fn a_prompt_finds_its_line_by_the_command_even_when_the_mac_masked_its_text() {
    let mut feed = Feed::default();
    feed.show(Some(view(vec![], vec![], Status::Idle)), 0.0);
    feed.prompt("c1", "key sk-123", vec![], 0.0);
    feed.prompt("c2", "same", vec![], 0.0);
    feed.prompt("c3", "same", vec![], 0.0);
    feed.prompt("c1", "noted once", vec![], 0.0);
    let lines = vec![
        sent_by(1, "same", "c3"),
        sent_by(2, "key ********", "c1"),
        sent_by(3, "same", "elsewhere"),
    ];
    let arrived = feed.show(Some(view(lines, vec![], Status::Running)), 1.0);
    assert_eq!(
        arrived.commands,
        ["c1", "c3"],
        "a line of another command is no text match"
    );
    assert!(matches!(&feed.rows(1.0)[..], [.., Row::Prompt { id, .. }] if id == "c2"));
    feed.hear("c2", &ide_companion::deliver::Delivery::Delivered);
    let lines = vec![sent_by(1, "same", "c3"), line(4, Role::User, "same")];
    assert_eq!(
        feed.show(Some(view(lines, vec![], Status::Running)), 1.0).commands,
        ["c2"]
    );
}

#[test]
fn a_thread_is_followed_while_its_agent_works_and_not_once_it_is_done() {
    let mut feed = Feed::default();
    feed.show(Some(view(vec![], vec![], Status::Running)), 0.0);
    assert!(feed.follows_mac() && !feed.waits_for_mac());
    feed.show(
        Some(view(vec![line(1, Role::Agent, "done")], vec![], Status::Idle)),
        0.0,
    );
    assert!(!feed.follows_mac());
    feed.show(Some(view(vec![], vec![], Status::Waiting)), 0.0);
    assert!(!feed.follows_mac());
}

#[test]
fn a_prompt_of_images_alone_hands_its_files_back_once_the_mac_has_it() {
    let mut feed = Feed::default();
    feed.show(Some(view(vec![], vec![], Status::Idle)), 0.0);
    let images = vec![PathBuf::from("/tmp/a.jpg"), PathBuf::from("/tmp/b.jpg")];
    feed.prompt("c1", "", images.clone(), 0.0);
    assert!(matches!(&feed.rows(1.0)[..], [Row::Prompt { images: shown, .. }] if *shown == images));
    assert_eq!(feed.show(None, 1.0), Arrived::default());
    feed.hear("c1", &ide_companion::deliver::Delivery::Delivered);
    let lines = vec![line(1, Role::User, &ide_companion::with_images("", "2 images"))];
    let arrived = feed.show(Some(view(lines, vec![], Status::Running)), 1.0);
    assert_eq!(arrived.images, [("c1".to_owned(), images)]);
    assert!(matches!(&feed.rows(1.0)[..], [Row::Line(l)] if l.id == 1));
    feed.prompt("c2", "look", vec![PathBuf::from("/tmp/c.jpg")], 0.0);
    feed.hear("c2", &ide_companion::deliver::Delivery::Delivered);
    let lines = vec![
        line(1, Role::User, "📷 2 images"),
        line(2, Role::User, &ide_companion::with_images("look", "1 image")),
    ];
    assert_eq!(
        feed.show(Some(view(lines, vec![], Status::Running)), 1.0).images.len(),
        1
    );
}

#[test]
fn a_choice_of_model_shows_until_the_mac_has_it() {
    let setting = |id: &str| Setting {
        id: id.into(),
        label: id.to_uppercase(),
    };
    let mut feed = Feed::default();
    feed.show(Some(view(vec![], vec![], Status::Idle)), 0.0);
    assert_eq!(feed.chip(0.0), None);
    let offering = |model: &str| ThreadView {
        model: Some(setting(model)),
        effort: Some(setting("low")),
        models: vec![setting("opus"), setting("sonnet")],
        efforts: vec![setting("low"), setting("high")],
        ..view(vec![], vec![], Status::Idle)
    };
    feed.show(Some(offering("opus")), 0.0);
    feed.configure(Some("sonnet"), Some("high"), 0.0);
    let chip = feed.chip(1.0).expect("a chip");
    assert_eq!(
        (chip.model, chip.effort),
        (Some(setting("sonnet")), Some(setting("high")))
    );
    feed.show(Some(offering("sonnet")), 0.0);
    let chip = feed.chip(1.0).expect("a chip");
    assert_eq!(chip.effort, Some(setting("high")));
    assert_eq!(
        feed.chip(COMMAND_LIFETIME_MS + 1.0).and_then(|c| c.effort),
        Some(setting("low"))
    );
    feed.unconfigure();
    assert_eq!(feed.chip(1.0).and_then(|c| c.model), Some(setting("sonnet")));
    feed.configure(Some("gone"), None, 0.0);
    assert_eq!(feed.chip(1.0).and_then(|c| c.model), Some(setting("sonnet")));
}

#[test]
fn a_chosen_mode_shows_until_the_thread_runs_in_another() {
    let mode = |id: &str, section: u8, checked: bool| ModeChoice {
        id: id.into(),
        label: id.into(),
        symbol: None,
        section,
        checked,
        enabled: true,
    };
    let running = |id: &str| ThreadView {
        modes: vec![
            mode("default", 0, id == "default"),
            mode("plan", 0, id == "plan"),
            mode("auto", 0, id == "auto"),
            mode("ask", 1, true),
        ],
        ..view(vec![], vec![], Status::Idle)
    };
    let shown = |feed: &Feed, now| feed.chip(now).map(|c| checked(&c.modes)).unwrap_or_default();
    let mut feed = Feed::default();
    feed.show(Some(running("default")), 0.0);
    feed.set_mode("plan", 0.0);
    assert_eq!(shown(&feed, 1.0), ["plan", "ask"]);
    assert_eq!(shown(&feed, MODE_PATIENCE_MS + 1.0), ["default", "ask"]);
    feed.show(Some(running("default")), 0.0);
    assert_eq!(shown(&feed, 1.0), ["plan", "ask"]);
    feed.show(Some(running("auto")), 0.0);
    assert_eq!(shown(&feed, 1.0), ["auto", "ask"]);
    feed.set_mode("plan", 0.0);
    feed.unconfigure();
    assert_eq!(shown(&feed, 1.0), ["auto", "ask"]);
    feed.set_mode("gone", 0.0);
    assert_eq!(shown(&feed, 1.0), ["auto", "ask"]);
}

#[test]
fn open_requests_leave_the_history_and_answers_wait_for_the_mac() {
    let request = Request {
        entry: 2,
        kind: RequestKind::Permission,
        title: "Edit".into(),
        detail: String::new(),
        choices: vec![Choice {
            id: "allow".into(),
            label: "Allow".into(),
            allows: true,
            always: false,
        }],
        takes_text: true,
        questions: Vec::new(),
        token: "t2".into(),
        declinable: false,
        reads: false,
    };
    let lines = vec![line(1, Role::Agent, "hi"), line(2, Role::Request, "Edit")];
    let mut feed = Feed::default();
    feed.show(Some(view(lines.clone(), vec![request.clone()], Status::Waiting)), 0.0);
    assert_eq!(feed.rows(0.0).len(), 1);
    assert_eq!(feed.typed_answer().map(|r| r.entry), Some(2));
    feed.prompt("c1", "later", vec![], 0.0);
    let queued = |feed: &Feed| {
        matches!(
            feed.rows(1.0).last(),
            Some(Row::Prompt {
                state: Sending::Queued,
                ..
            })
        )
    };
    assert!(
        matches!(
            feed.rows(COMMAND_LIFETIME_MS + 1.0).last(),
            Some(Row::Prompt {
                state: Sending::Unsent(Unsent::Expired),
                ..
            })
        ),
        "one the Mac never took is not sent once it ran out"
    );
    feed.hear("c1", &ide_companion::deliver::Delivery::Delivered);
    assert!(queued(&feed), "one the Mac took waits for the request");
    feed.forget("c1");
    feed.answer(2, "allow");
    assert_eq!(feed.typed_answer(), None);
    assert_eq!(feed.answered(2), Some("allow"));
    feed.show(None, 0.0);
    assert_eq!(feed.answered(2), Some("allow"));
    feed.show(Some(view(lines.clone(), vec![], Status::Running)), 0.0);
    assert_eq!(feed.answered(2), None);
    assert_eq!(feed.rows(0.0).len(), 2);
    feed.toggle(1);
    assert!(feed.expanded(1));
    let older = Request {
        takes_text: false,
        ..request
    };
    feed.show(Some(view(lines, vec![older], Status::Waiting)), 0.0);
    assert_eq!(feed.typed_answer(), None);
}

#[test]
fn a_typed_message_answers_only_the_one_request_that_waits_and_names_its_token() {
    let request = |entry: u64, token: &str| Request {
        entry,
        kind: RequestKind::Question,
        title: "Which?".into(),
        detail: String::new(),
        choices: Vec::new(),
        takes_text: true,
        questions: Vec::new(),
        token: token.into(),
        declinable: true,
        reads: false,
    };
    let mut feed = Feed::default();
    feed.show(Some(view(vec![], vec![request(1, "a")], Status::Waiting)), 0.0);
    assert_eq!(feed.typed_answer().map(|r| r.entry), Some(1));
    assert_eq!(feed.token(1).as_deref(), Some("a"));
    assert_eq!(feed.token(2), None);
    feed.show(
        Some(view(vec![], vec![request(1, "a"), request(2, "b")], Status::Waiting)),
        0.0,
    );
    assert_eq!(feed.typed_answer(), None, "with two open the message is a message");
    feed.show(Some(view(vec![], vec![request(1, "")], Status::Waiting)), 0.0);
    assert_eq!(feed.typed_answer(), None, "an older Mac names no request");
}

#[test]
fn a_compacting_agent_works() {
    let mut feed = Feed::default();
    feed.show(
        Some(ThreadView {
            compacting: true,
            ..view(vec![], vec![], Status::Idle)
        }),
        0.0,
    );
    assert!(feed.working() && feed.compacting() && feed.follows_mac());
    assert_eq!(feed.rows(0.0).last(), Some(&Row::Compacting));
}

#[test]
fn tool_calls_in_a_row_fold_into_one_row_that_keeps_failures_in_view() {
    let lines = vec![
        tool(1, Step::Done),
        tool(2, Step::Failed),
        tool(3, Step::Running),
        line(4, Role::Agent, "done"),
        tool(5, Step::Done),
    ];
    let mut feed = Feed::default();
    feed.show(Some(view(lines, vec![], Status::Running)), 0.0);
    let ids = |feed: &Feed| {
        feed.rows(0.0)
            .iter()
            .map(|r| match r {
                Row::Line(l) => l.id,
                Row::Tools { id, .. } => id + 100,
                Row::Pictures { .. } | Row::Prompt { .. } | Row::Compacting | Row::Trimmed => 0,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        feed.rows(0.0)[0],
        Row::Tools {
            id: 1,
            count: 3,
            unfinished: 1
        }
    );
    assert_eq!(ids(&feed), [101, 2, 4, 5]);
    feed.toggle(1);
    assert_eq!(ids(&feed), [101, 1, 2, 3, 4, 5]);
    feed.toggle(1);
    assert_eq!(ids(&feed), [101, 2, 4, 5]);
}

#[test]
fn a_known_model_shows_its_chip_even_without_choices() {
    let setting = |id: &str| Setting {
        id: id.into(),
        label: id.to_uppercase(),
    };
    let mut feed = Feed::default();
    feed.show(Some(view(vec![], vec![], Status::Idle)), 0.0);
    assert_eq!(feed.chip(0.0), None, "nothing named, nothing offered");
    feed.show(
        Some(ThreadView {
            model: Some(setting("opus")),
            ..view(vec![], vec![], Status::Idle)
        }),
        0.0,
    );
    let chip = feed.chip(0.0).expect("a chip for the parked thread's model");
    assert!(chip.settings() && !chip.offers());
    assert_eq!(chip.model, Some(setting("opus")));
    feed.show(
        Some(ThreadView {
            efforts: vec![setting("high")],
            ..view(vec![], vec![], Status::Idle)
        }),
        0.0,
    );
    let chip = feed.chip(0.0).expect("a chip to choose from");
    assert!(chip.settings() && chip.offers() && chip.model.is_none());
    feed.show(
        Some(ThreadView {
            modes: vec![ModeChoice {
                id: "plan".into(),
                label: "Plan".into(),
                symbol: None,
                section: 0,
                checked: true,
                enabled: true,
            }],
            ..view(vec![], vec![], Status::Idle)
        }),
        0.0,
    );
    assert!(
        !feed.chip(0.0).expect("the mode chip").settings(),
        "only the mode chip shows"
    );
}

#[test]
fn a_trimmed_thread_says_so() {
    let mut feed = Feed::default();
    assert!(!feed.trimmed());
    feed.show(
        Some(ThreadView {
            trimmed: true,
            ..view(vec![line(1, Role::Agent, "… end")], vec![], Status::Idle)
        }),
        0.0,
    );
    assert!(feed.trimmed());
    assert!(matches!(&feed.rows(0.0)[..], [Row::Trimmed, Row::Line(l)] if l.id == 1));
}

#[test]
fn a_prompt_sent_before_the_thread_was_read_is_matched_only_by_its_command() {
    let mut feed = Feed::default();
    feed.prompt("c1", "go", vec![], 0.0);
    assert_eq!(feed.known("c1"), None);
    let lines = vec![line(1, Role::User, "go")];
    let arrived = feed.show(Some(view(lines.clone(), vec![], Status::Idle)), 1.0);
    assert!(
        arrived.commands.is_empty(),
        "an old line of the same text is not the prompt"
    );
    let mut lines = lines;
    lines.push(sent_by(2, "go", "c1"));
    assert_eq!(
        feed.show(Some(view(lines, vec![], Status::Running)), 2.0).commands,
        ["c1"]
    );
}

#[test]
fn a_prompt_from_the_outbox_matches_by_text_only_against_the_lines_it_knew() {
    let mut feed = Feed::default();
    feed.show(
        Some(view(
            vec![line(5, Role::User, "go"), line(3, Role::User, "x")],
            vec![],
            Status::Idle,
        )),
        0.0,
    );
    feed.prompt("c1", "go", vec![], 0.0);
    assert_eq!(feed.known("c1"), Some(vec![3, 5]));
    let mut again = Feed::default();
    again.restore("c1", ("go", vec![], 0.0), Some(HashSet::from([3, 5])), None);
    again.restore("c2", ("go", vec![], 0.0), None, Some(Sending::Unclear));
    let lines = vec![line(3, Role::User, "x"), line(5, Role::User, "go")];
    assert!(
        again
            .show(Some(view(lines.clone(), vec![], Status::Idle)), 1.0)
            .commands
            .is_empty()
    );
    let mut lines = lines;
    lines.push(line(6, Role::User, "go"));
    again.hear("c1", &ide_companion::deliver::Delivery::Delivered);
    assert_eq!(
        again.show(Some(view(lines, vec![], Status::Running)), 2.0).commands,
        ["c1"]
    );
    assert_eq!(sending(&again, 2.0), [Sending::Unclear]);
    assert!(sending(&again, 2.0)[0].retries());
    assert_eq!(
        sending(&again, COMMAND_LIFETIME_MS + 1.0),
        [Sending::Unsent(Unsent::Unclear)],
        "once it ran out it goes back into the input field instead"
    );
}

#[test]
fn a_prompt_whose_image_is_gone_shows_as_not_sent() {
    let mut feed = Feed::default();
    let unsent = Some(Sending::Unsent(Unsent::ImageGone));
    feed.restore("c1", ("look", vec![PathBuf::from("/gone.jpg")], 0.0), None, unsent);
    assert_eq!(sending(&feed, 1.0), [Sending::Unsent(Unsent::ImageGone)]);
    assert!(!feed.waits_for_mac());
}

#[test]
fn the_pictures_of_a_closed_group_show_under_it_in_the_calls_order() {
    let with = |line: Line, pictures: usize| Line { pictures, ..line };
    let mut feed = Feed::default();
    feed.show(
        Some(ThreadView {
            lines: vec![
                with(tool(1, Step::Done), 2),
                tool(2, Step::Done),
                with(tool(3, Step::Done), 1),
                line(4, Role::Agent, "Done."),
                with(tool(5, Step::Done), 1),
            ],
            ..ThreadView::default()
        }),
        0.0,
    );
    let shown = |all: Vec<(u64, usize)>| Row::Pictures { all, sent: false };
    let group = shown(vec![(1, 0), (1, 1), (3, 0)]);
    let rows = feed.rows(0.0);
    assert!(matches!(rows[0], Row::Tools { count: 3, .. }));
    assert_eq!(rows[1], group);
    assert_eq!(rows[4], shown(vec![(5, 0)]));
    assert_eq!(rows.len(), 5);
    feed.toggle(1);
    assert_eq!(feed.rows(0.0)[4], group, "after the calls once they show");
}

#[test]
fn a_subagents_pictures_follow_those_of_its_call() {
    let call = Line {
        pictures: 1,
        below: vec![ide_companion::Pictured { entry: 7, pictures: 2 }],
        ..tool(1, Step::Done)
    };
    let mut feed = Feed::default();
    feed.show(Some(view(vec![call], vec![], Status::Idle)), 0.0);
    let all = vec![(1, 0), (7, 0), (7, 1)];
    assert_eq!(feed.rows(0.0)[1], Row::Pictures { all, sent: false });
}

#[test]
fn the_users_pictures_show_above_the_message_in_place_of_their_count() {
    let sent = |id: u64, text: &str| Line {
        pictures: 1,
        ..line(id, Role::User, &ide_companion::with_images(text, "1 image"))
    };
    let mut feed = Feed::default();
    feed.show(
        Some(view(vec![sent(1, "look"), sent(2, "")], vec![], Status::Idle)),
        0.0,
    );
    let rows = feed.rows(0.0);
    let shown = |id: u64| Row::Pictures {
        all: vec![(id, 0)],
        sent: true,
    };
    assert_eq!((&rows[0], &rows[2]), (&shown(1), &shown(2)));
    assert!(matches!(&rows[1], Row::Line(line) if line.text == "look"));
    assert_eq!(rows.len(), 3);
}
