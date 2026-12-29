#[test]
fn a_presence_record_carries_the_commands_of_the_last_seconds_and_reads_an_older_single_one() {
    let command = |n: u32, sent: f64| Command {
        id: format!("c{n}"),
        sent,
        action: Action::Stop { session: "s".into() },
        spoken: false,
    };
    let recent: Vec<Command> = (0..12).map(|n| command(n, 100_000.0 + f64::from(n))).collect();
    let kept = commands(&hint_json(&recent));
    assert_eq!(kept.len(), HINT_KEEP);
    assert_eq!(kept.last().map(|c| c.id.as_str()), Some("c11"));
    let old = [command(0, 0.0), command(1, HINT_KEEP_MS + 1.0)];
    assert_eq!(commands(&hint_json(&old)), vec![old[1].clone()]);
    assert_eq!(commands(&to_json(&old[0])), vec![old[0].clone()]);
    assert!(commands("{").is_empty());
}
use super::*;

fn line(id: u64, text: &str) -> Line {
    Line {
        id,
        role: Role::Agent,
        text: text.into(),
        tool: None,
        streaming: false,
        command: None,
        pictures: 0,
        below: Vec::new(),
    }
}

#[test]
fn a_new_thread_names_its_images_and_reads_and_writes_as_before_without_any() {
    let new = |images: Vec<Image>| Action::NewThread {
        workspace: "m-w".into(),
        agent: "claude".into(),
        prompt: Some("look".into()),
        images,
    };
    let older = r#"{"new_thread":{"workspace":"m-w","agent":"claude","prompt":"look"}}"#;
    assert_eq!(from_json::<Action>(older), Some(new(Vec::new())));
    assert_eq!(to_json(&new(Vec::new())), older);
    let mut with = new(jpegs([Some("plan".to_owned()), None]));
    assert_eq!(from_json::<Action>(&to_json(&with)), Some(with.clone()));
    let fields: Vec<&str> = with.images().iter().map(|image| image.field.as_str()).collect();
    assert_eq!(fields, ["image0", "image1"]);
    assert_eq!(with.images_mut().len(), 2);
    assert_eq!(new(jpegs(vec![None; MAX_IMAGES + 1])).images().len(), MAX_IMAGES);
    assert!(Action::Stop { session: "s".into() }.images().is_empty());
}

#[test]
fn a_typed_answer_survives_its_record_and_an_older_answer_reads() {
    let typed = Action::Answer {
        session: "a-1".into(),
        entry: 4,
        choice: TEXT_CHOICE.into(),
        text: Some("use Postgres".into()),
        answers: Vec::new(),
        token: "17".into(),
    };
    assert_eq!(from_json::<Action>(&to_json(&typed)), Some(typed));
    let older = r#"{"Answer":{"session":"a-1","entry":4,"choice":"q0.1"}}"#;
    assert_eq!(
        from_json::<Action>(older),
        Some(Action::Answer {
            session: "a-1".into(),
            entry: 4,
            choice: "q0.1".into(),
            text: None,
            answers: Vec::new(),
            token: String::new(),
        })
    );
    assert_eq!(
        to_json(&from_json::<Action>(older).expect("reads")),
        r#"{"answer":{"session":"a-1","entry":4,"choice":"q0.1"}}"#
    );
    let request = r#"{"entry":1,"kind":"Question","title":"t","detail":"","choices":[]}"#;
    let older = from_json::<Request>(request).expect("an older Mac's request");
    assert!(!older.takes_text && older.questions.is_empty());
}

#[test]
fn commands_survive_their_record_and_know_their_mac() {
    let command = Command {
        id: "1".into(),
        sent: 1000.0,
        action: Action::Prompt {
            session: "abcd1234-7-3".into(),
            text: "run the tests".into(),
            images: vec![],
        },
        spoken: false,
    };
    let read: Command = from_json(&to_json(&command)).expect("reads back");
    assert_eq!(read, command);
    assert_eq!(read.record(), "cmd-1");
    assert!(read.is_for("abcd1234"));
    assert!(!read.is_for("abcd"));
    assert!(!read.expired(1000.0 + COMMAND_LIFETIME_MS));
    assert!(read.expired(1001.0 + COMMAND_LIFETIME_MS));
    assert!(!read.expired(1000.0 - COMMAND_AHEAD_MS), "a phone clock a little ahead");
    assert!(read.expired(999.0 - COMMAND_AHEAD_MS), "a phone clock far ahead");
}

#[test]
fn prompts_carry_their_images_and_older_ones_read_without() {
    let command = Command {
        id: "2".into(),
        sent: 1000.0,
        action: Action::Prompt {
            session: "abcd1234-7-3".into(),
            text: String::new(),
            images: (0..MAX_IMAGES)
                .map(|n| Image {
                    name: (n == 0).then(|| "IMG_0001.jpg".into()),
                    media_type: "image/jpeg".into(),
                    field: image_field(n),
                    data: None,
                })
                .collect(),
        },
        spoken: false,
    };
    let read: Command = from_json(&to_json(&command)).expect("reads back");
    assert_eq!(read, command);
    let old = r#"{"id":"3","sent":1.0,"action":{"Prompt":{"session":"a-1","text":"hi"}}}"#;
    let read: Command = from_json(old).expect("reads without images");
    assert_eq!(
        read.action,
        Action::Prompt {
            session: "a-1".into(),
            text: "hi".into(),
            images: vec![],
        }
    );
    assert_eq!(image_field(3), "image3");
}

#[test]
fn threads_offer_settings_and_older_records_read_without() {
    let setting = |id: &str| Setting {
        id: id.into(),
        label: id.to_uppercase(),
    };
    let view = ThreadView {
        session: "a-1".into(),
        model: Some(setting("opus")),
        effort: Some(setting("high")),
        models: vec![setting("opus"), setting("sonnet")],
        efforts: vec![setting("low"), setting("high")],
        ..ThreadView::default()
    };
    assert_eq!(from_json::<ThreadView>(&to_json(&view)), Some(view));
    let old =
        r#"{"session":"a-1","workspace":"a","title":"t","agent":"claude","status":"Idle","lines":[],"requests":[]}"#;
    let read: ThreadView = from_json(old).expect("reads without settings");
    assert!(read.model.is_none() && read.models.is_empty() && read.efforts.is_empty());
    let configure = Action::Configure {
        session: "abcd1234-7-3".into(),
        model: None,
        effort: Some("high".into()),
    };
    assert_eq!(configure.target(), "abcd1234-7-3");
}

#[test]
fn threads_offer_modes_that_older_records_and_macs_leave_out() {
    let choice = |id: &str, checked: bool, enabled: bool| ModeChoice {
        id: id.into(),
        label: id.to_uppercase(),
        symbol: Some("hand.raised".into()),
        section: u8::from(id == "all"),
        checked,
        enabled,
    };
    let view = ThreadView {
        session: "a-1".into(),
        modes: vec![choice("ask", true, true), choice("all", false, false)],
        ..ThreadView::default()
    };
    let json = to_json(&view);
    assert_eq!(from_json::<ThreadView>(&json), Some(view));
    assert!(!to_json(&ThreadView::default()).contains("modes"));
    let lean = r#"{"id":"plan","label":"Plan"}"#;
    let read: ModeChoice = from_json(lean).expect("reads with defaults");
    assert!(read.enabled && !read.checked && read.section == 0 && read.symbol.is_none());
    let set = Action::SetMode {
        session: "abcd1234-7-3".into(),
        mode: "plan".into(),
    };
    assert_eq!(set.target(), "abcd1234-7-3");
    assert_eq!(from_json::<Action>(&to_json(&set)), Some(set));
}

#[test]
fn a_messages_image_line_comes_off_again() {
    let both = with_images("look at this ", "2 images");
    assert_eq!(both, "look at this\n📷 2 images");
    assert_eq!(without_images(&both), "look at this");
    assert_eq!(with_images("", "1 image"), "📷 1 image");
    assert_eq!(without_images(&with_images("", "1 image")), "");
    assert_eq!(without_images("a\nb"), "a\nb");
}

#[test]
fn notices_name_what_a_tap_opens() {
    for notice in [
        Notice::Waits("abcd1234-7-3".into()),
        Notice::Done("abcd1234-7-3".into()),
        Notice::Order("abcd1234-7-order-o-17".into()),
        Notice::Ci("abcd1234-7".into()),
    ] {
        assert_eq!(Notice::of_record(&notice.record(42)), Some(notice));
    }
    assert_eq!(Notice::of_record("thread-a-1"), None);
    assert_eq!(Notice::of_record("wait-a-x"), None);
    assert_eq!(Notice::of_record("wait--1"), None);
}

#[test]
fn a_long_thread_keeps_its_newest_lines() {
    let mut view = ThreadView {
        session: "s".into(),
        lines: (0..100).map(|n| line(n, &"x".repeat(100))).collect(),
        ..ThreadView::default()
    };
    let json = fit(&mut view, 2_000);
    assert_eq!(json, to_json(&view));
    assert!(json.len() <= 2_000);
    assert_eq!(view.lines.last().map(|l| l.id), Some(99));
    assert!(view.lines.len() < 100);
    assert!(view.trimmed);
    assert_eq!(thread_record("a-1"), "thread-a-1");
    let mut short = ThreadView {
        lines: vec![line(1, "a")],
        ..ThreadView::default()
    };
    fit(&mut short, 2_000);
    assert!(!short.trimmed && !to_json(&short).contains("trimmed"));
}

#[test]
fn a_newest_line_stays_whole_while_older_ones_can_go() {
    let whole = ThreadView {
        session: "s".into(),
        lines: (0..20).map(|n| line(n, &"x".repeat(100))).collect(),
        ..ThreadView::default()
    };
    for bytes in 1_000..1_400 {
        let mut view = whole.clone();
        assert!(fit(&mut view, bytes).len() <= bytes);
        assert!(view.trimmed);
        assert!(view.lines.iter().all(|line| line.text.len() == 100), "{bytes}");
    }
}

#[test]
fn a_newest_line_too_large_on_its_own_keeps_its_end() {
    let mut view = ThreadView {
        session: "s".into(),
        lines: vec![line(1, "old"), line(2, &format!("{}ende", "ä".repeat(5_000)))],
        ..ThreadView::default()
    };
    let json = fit(&mut view, 2_000);
    assert!(json.len() <= 2_000, "{}", json.len());
    assert_eq!(view.lines.len(), 1);
    let kept = &view.lines[0].text;
    assert!(kept.starts_with("… ") && kept.ends_with("ende"), "{kept}");
    assert!(view.trimmed);
}

#[test]
fn a_new_request_under_an_old_entry_id_has_another_token_and_notice() {
    let token = request_token("t1", 7, "r1", 1_000);
    assert_eq!(token, request_token("t1", 7, "r1", 1_000));
    for other in [
        request_token("t2", 7, "r1", 1_000),
        request_token("t1", 8, "r1", 1_000),
        request_token("t1", 7, "r2", 1_000),
        request_token("t1", 7, "r1", 1_001),
    ] {
        assert_ne!(token, other);
    }
    let record = wait_record("abcd1234-7-3", &token);
    assert_eq!(Notice::of_record(&record), Some(Notice::Waits("abcd1234-7-3".into())));
}

#[test]
fn an_answer_of_an_older_iphone_carries_no_token() {
    let old = r#"{"Answer":{"session":"s","entry":3,"choice":"allow"}}"#;
    let Action::Answer { token, .. } = from_json::<Action>(old).unwrap() else {
        panic!("an answer")
    };
    assert!(token.is_empty());
}

#[test]
fn records_name_their_kinds_in_one_style_and_those_of_older_versions_read() {
    fn both<T: serde::de::DeserializeOwned + Serialize + PartialEq + std::fmt::Debug>(older: &str, today: &str) {
        let read: T = from_json(older).expect("the older form reads");
        assert_eq!(to_json(&read), today);
        assert_eq!(from_json::<T>(today), Some(read));
    }
    both::<crate::Status>(r#""Running""#, r#""running""#);
    both::<crate::Kind>(r#""Terminal""#, r#""terminal""#);
    both::<crate::Outcome>(r#"{"Refused":"why"}"#, r#"{"refused":"why"}"#);
    both::<Action>(r#"{"Stop":{"session":"s"}}"#, r#"{"stop":{"session":"s"}}"#);
    both::<crate::GitSummary>(
        r#"{"branch":"main","changes":1,"ahead":0,"behind":0,"lines":[3,4]}"#,
        r#"{"branch":"main","changes":1,"ahead":0,"behind":0,"lines":{"added":3,"removed":4}}"#,
    );
}

#[test]
fn keys_and_text_for_a_terminal_travel_by_name() {
    let keys = Action::TypeKeys {
        session: "mac-t7".into(),
        keys: vec![TypedKey::Up, TypedKey::BackTab, TypedKey::NewLine],
        running: Some("claude".into()),
    };
    let json = r#"{"type_keys":{"session":"mac-t7","keys":["up","back_tab","new_line"],"running":"claude"}}"#;
    assert_eq!(to_json(&keys), json);
    assert_eq!(from_json::<Action>(json), Some(keys.clone()));
    assert_eq!(keys.target(), "mac-t7");
    let text = Action::TypeText {
        session: "mac-t7".into(),
        text: "one\ntwo".into(),
        enter: false,
        running: None,
    };
    let json = r#"{"type_text":{"session":"mac-t7","text":"one\ntwo","running":null}}"#;
    assert_eq!(to_json(&text), json);
    assert_eq!(from_json::<Action>(json), Some(text));
    let unknown = r#"{"type_keys":{"session":"s","keys":["hyper"],"running":null}}"#;
    assert_eq!(
        from_json::<Action>(unknown),
        None,
        "nothing is typed of what is not understood"
    );
}
