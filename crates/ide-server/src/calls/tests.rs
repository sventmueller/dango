use ide_session::Prompt;

use super::*;

fn may_come_again(call: Call) -> bool {
    match Subject::of(call) {
        Subject::Session(call, _) => call.may_come_again(),
        _ => false,
    }
}

fn session(command: &Command) -> Call {
    Call::Session {
        id: 7,
        command: Content::of(command).unwrap(),
        once: None,
    }
}

fn factory(call: &ide_leitstand::wire::Call) -> Call {
    Call::Addon {
        addon: ORDERS.to_owned(),
        call: Content::of(call).unwrap(),
    }
}

#[test]
fn only_what_reads_may_be_refused_for_want_of_room() {
    use ide_leitstand::wire::Call as FactoryCall;
    let open = Command::Open("feed".into());
    for call in [
        session(&open),
        session(&Command::Read(Vec::new())),
        session(&Command::Thread),
        Call::SessionList,
    ] {
        let asked = format!("{call:?}");
        assert!(may_come_again(call), "{asked}");
    }
    let prompt = Command::Send(ide_session::Prompt::new("x"));
    for call in [
        session(&prompt),
        session(&Command::StopTurn),
        factory(&FactoryCall::Running),
        Call::EndSession { id: 7 },
        Call::Addon {
            addon: ide_wire::capability::PHONE.to_owned(),
            call: Content::of(&ide_companion::wire::PhoneCall::Snapshot).expect("serializes"),
        },
    ] {
        let asked = format!("{call:?}");
        assert!(!may_come_again(call), "{asked}");
    }
}

#[test]
fn only_calls_that_may_begin_work_wait_for_a_restart() {
    let content = |command: &Command| Content::of(command).unwrap();
    let addon = |addon: &str, call: &str| Call::Addon {
        addon: addon.into(),
        call: Content::from_text(call.into()).unwrap(),
    };
    let command = |command: &Command| Call::Session {
        id: 1,
        command: content(command),
        once: None,
    };
    let once = |command: &Command| Call::Session {
        id: 1,
        command: content(command),
        once: Some("o".into()),
    };
    for begins in [
        command(&Command::Send(Prompt::new("go"))),
        once(&Command::Join(Prompt::new("go"))),
        Call::StartSession {
            launch: Content::from_text("{}".into()).unwrap(),
            once: "o".into(),
        },
        Call::StartTab {
            once: "k".into(),
            tab: "t".into(),
            launch: None,
        },
        addon(PHONE, r#"{"method":"command","params":{}}"#),
        addon(ORDERS, "{}"),
    ] {
        let asked = format!("{begins:?}");
        assert!(Subject::of(begins).begins_work(), "{asked}");
    }
    for passes in [
        command(&Command::State),
        once(&Command::Thread),
        command(&Command::Open("tab".into())),
        Call::EndSession { id: 1 },
        Call::CloseTab { tab: "t".into() },
        Call::Status,
        Call::Restart { if_idle: true },
        Call::Restart { if_idle: false },
        Call::Shutdown,
        Call::Session {
            id: 1,
            command: Content::from_text("\"no command\"".into()).unwrap(),
            once: None,
        },
        addon(PHONE, r#"{"method":"snapshot"}"#),
    ] {
        let asked = format!("{passes:?}");
        assert!(!Subject::of(passes).begins_work(), "{asked}");
    }
}

#[test]
fn a_call_after_a_session_method_is_told_as_that_method_is() {
    let after = |method: &str| {
        let earlier = Earlier {
            method: method.to_owned(),
            once: "o".to_owned(),
        };
        match Subject::of(Call::After(earlier)) {
            Subject::Session(SessionCall::After(_), verb) => verb.map(|verb| verb.method),
            other => panic!("not about a session: {other:?}"),
        }
    };
    let prompt = Call::Session {
        id: 1,
        command: Content::of(&Command::Send(Prompt::new("go"))).expect("serializes"),
        once: Some("o".into()),
    };
    let method = prompt.verb().expect("a method on a session").method;
    assert_eq!(after(method), Some(method));
    assert_eq!(after("tab/open"), None);
}
