use ide_factory::HunkId;

use super::*;

fn once() -> String {
    "c".into()
}

fn across<T: Serialize + serde::de::DeserializeOwned>(value: &T) -> T {
    serde_json::from_str(&serde_json::to_string(value).unwrap()).unwrap()
}

#[test]
fn the_calls_cross_as_json_with_what_they_carry() {
    let order = OrderId("o-7".into());
    let accept = Call::Command {
        root: "/w".into(),
        command: Command::Accept {
            order: order.clone(),
            fingerprint: ide_factory::Fingerprint::new("f"),
            rejected: vec![HunkId("h".into())],
        },
        once: once(),
    };
    assert_eq!(accept.once(), Some("c"));
    let Call::Command {
        root,
        command: Command::Accept { rejected, .. },
        ..
    } = across(&accept)
    else {
        panic!("the command crosses as itself");
    };
    assert_eq!((root, rejected), (PathBuf::from("/w"), vec![HunkId("h".into())]));
    let settings = Call::Settings {
        revision: 3,
        defaults: UserDefaults::default(),
    };
    assert!(matches!(across(&settings), Call::Settings { revision: 3, .. }));
    let picture = Call::KeepFile {
        root: "/w".into(),
        draft: "d-1".into(),
        file: KeptFile::Picture {
            name: "a.png".into(),
            data: vec![1, 2],
        },
    };
    assert!(matches!(across(&picture), Call::KeepFile { file: KeptFile::Picture { data, .. }, .. } if data == [1, 2]));
}

#[test]
fn names_cross_as_the_text_earlier_builds_wrote() {
    for text in [
        r#"{"method":"command","params":{"folder":"/w","command":{"accept":{"order":"o-7","fingerprint":"f","rejected":["h"]}},"once":"c"}}"#,
        r#"{"method":"command","params":{"folder":"/w","command":{"confirm_gates":{"hash":"abc"}},"once":"c"}}"#,
        r#"{"method":"session_tab","params":{"session":7,"event":{"answered":{"request":"r-1"}}}}"#,
    ] {
        let call: Call = serde_json::from_str(text).unwrap();
        assert_eq!(serde_json::to_string(&call).unwrap(), text);
    }
    let found = r#"{"session":7,"badge":"B","title":"T"}"#;
    let read: FoundSession = serde_json::from_str(found).unwrap();
    assert_eq!(read.id, SessionId::new(7));
    assert_eq!(serde_json::to_string(&read).unwrap(), found);
}

#[test]
fn what_the_views_read_crosses_back_as_it_left() {
    let notices = Notices {
        problems: vec![ide_factory::RestoreProblem {
            log: 0,
            order: Some(OrderId("o-1".into())),
            cut: true,
            stopped_at: Some(4),
            unreadable: false,
            newer: true,
            file: Some(ide_factory::UnreadFile {
                name: ide_factory::UnreadFile::DATES.into(),
                aside: None,
            }),
        }],
        ..Notices::default()
    };
    assert_eq!(across(&notices), notices);
    let panel = ide_factory::panel::Panel::default();
    assert_eq!(across(&panel), panel);
    let refusals = not_now();
    assert_eq!(across(&refusals)[0].why, ide_factory::Refused::NotNow);
    let event = Event::DraftStarted {
        root: "/w".into(),
        draft: "d-1".into(),
        outcome: Err(vec!["no".into()]),
    };
    assert_eq!(across(&event), event);
}

#[test]
fn a_forge_and_an_account_cross_without_the_keychain() {
    let forge = ide_ci::candidates("git@github.com:acme/widget.git", &[]).remove(0);
    let crossed = across(&Forge::of("origin".into(), &forge, Some("t".into())));
    assert_eq!(crossed.forge(), forge);
    assert_eq!(
        (crossed.remote.as_str(), crossed.token.as_deref()),
        ("origin", Some("t"))
    );
    let own_server = ide_ci::candidates("git@codeberg.org:acme/widget.git", &[]).remove(0);
    let mut crossed = across(&Forge::of("origin".into(), &own_server, None));
    assert_eq!(crossed.forge(), own_server);
    crossed.kind = None;
    crossed.gitlab = true;
    assert_eq!(crossed.forge().kind, ide_ci::Kind::GitLab, "as an older peer says it");
    let harness = ide_session::accounts::Harness::Claude;
    let own = ide_session::accounts::Account::own("Eigenes", harness);
    let chosen = ide_session::accounts::Chosen {
        account: own.clone(),
        accounts: "/accounts".into(),
        key: Some("sk".into()),
    };
    let back = across(&Account::of(&chosen)).chosen(harness).unwrap();
    assert_eq!((&back.account, back.key.as_deref()), (&own, Some("sk")));
}

#[test]
fn a_call_is_named_without_what_it_carries() {
    let root = PathBuf::from("/w");
    let picture = KeptFile::Picture {
        name: "a.png".into(),
        data: vec![0; 4],
    };
    let keep = Call::KeepFile {
        root: root.clone(),
        draft: "d-1".into(),
        file: picture,
    };
    assert_eq!(keep.name(), "KeepFile");
    assert_eq!(Call::Panel(root).name(), "Panel");
    assert_eq!(Call::Running.name(), "Running");
}

#[test]
fn an_automation_s_work_and_its_answers_cross_in_their_written_form() {
    for text in [
        r#"{"method":"automation_work","params":{"folder":"/w","automation":"a-1","work":{"work":"order","title":"Tidy","goal":"Go.","flow":"single"},"once":"c"}}"#,
        r#"{"method":"automation_work","params":{"folder":"/w","automation":"a-1","work":{"work":"issues","most":3},"once":"c"}}"#,
        r#"{"method":"order_states","params":{"folder":"/w","orders":["o-1"]}}"#,
        r#"{"method":"waiting_issues","params":{"folder":"/w","all":true}}"#,
        r#"{"method":"release_issue","params":{"folder":"/w","url":"https://x/issues/3","hash":"h","once":"c"}}"#,
        r#"{"method":"recurring","params":{"folder":"/w"}}"#,
    ] {
        let call: Call = serde_json::from_str(text).unwrap();
        assert_eq!(serde_json::to_string(&call).unwrap(), text);
    }
    for text in [
        r#"{"made":"orders","orders":[{"id":"o-1","title":"Tidy"}]}"#,
        r#"{"made":"nothing","why":{"reason":"still_open","order":"o-1","title":"Tidy"}}"#,
        r#"{"made":"nothing","why":{"reason":"refused","problems":[{"problem":"missing_goal"}]}}"#,
    ] {
        let made: Made = serde_json::from_str(text).unwrap();
        assert_eq!(serde_json::to_string(&made).unwrap(), text);
    }
    for text in [
        r#"{"outcome":"released","release":{"by":"sam","at":7,"how":"click","hash":"h"}}"#,
        r#"{"outcome":"refused","why":{"reason":"below_maintainer","by":"sam"}}"#,
    ] {
        let outcome: ReleaseOutcome = serde_json::from_str(text).unwrap();
        assert_eq!(serde_json::to_string(&outcome).unwrap(), text);
    }
    let line = r#"{"title":"Tidy","interval":{"every":"days","days":14},"on":false}"#;
    let read: RecurringLine = serde_json::from_str(line).unwrap();
    assert_eq!(serde_json::to_string(&read).unwrap(), line);
    let state = r#"{"id":"o-1","title":"Tidy","standing":"acceptance","reason":"r"}"#;
    let read: OrderState = serde_json::from_str(state).unwrap();
    assert_eq!(serde_json::to_string(&read).unwrap(), state);
}
