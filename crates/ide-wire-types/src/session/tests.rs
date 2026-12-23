use serde_json::{Value, json};

use super::*;
use crate::Call;
use crate::{Incoming, Message};

fn content(json: &Value) -> Content {
    Content::of(json).unwrap()
}

fn call(kind: Kind, id: u64, nested: &Value, once: Option<&str>) -> Call {
    let (nested, once) = (content(nested), once.map(str::to_owned));
    match kind {
        Kind::Command => Call::Session {
            id,
            command: nested,
            once,
        },
        Kind::Agent => Call::SessionHandle { id, call: nested, once },
    }
}

/// `call` as its request's method and params.
fn sent(call: &Call) -> (String, Value) {
    let body = Message::Call {
        id: 1,
        call: call.clone(),
    }
    .to_body()
    .unwrap();
    let mut sent: Value = serde_json::from_slice(&body).unwrap();
    (sent["method"].as_str().unwrap().to_owned(), sent["params"].take())
}

fn came(method: &str, params: &Value) -> Result<Call, Refusal> {
    let request = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    match Incoming::read(request.to_string().as_bytes()) {
        Incoming::Call { call, .. } => call,
        other => panic!("{other:?}"),
    }
}

/// The JSON of `verb`'s call with the field `a` where it carries something.
fn nested(verb: &Verb) -> Value {
    let mut variants = verb.call.rsplit('.');
    let last = variants.next().unwrap();
    let first = if verb.alone {
        json!(last)
    } else {
        json!({last: {"a": 1}})
    };
    variants.fold(first, |call, outer| match outer {
        MANAGE => json!({outer: {"place": {"cwd": "/w"}, "call": call}}),
        outer => json!({outer: call}),
    })
}

#[test]
fn a_call_on_a_session_is_a_method_with_everything_in_its_params() {
    for (kind, call_json, method, params) in [
        (
            Kind::Command,
            json!({"send": {"message": {"text": "x"}}}),
            "session/send",
            json!({"session": 5, "once": "o", "message": {"text": "x"}}),
        ),
        (
            Kind::Command,
            json!("stop_turn"),
            "session/stop",
            json!({"session": 5, "once": "o"}),
        ),
        (
            Kind::Agent,
            json!({"act": {"rename": {"name": "n"}}}),
            "session/rename",
            json!({"session": 5, "once": "o", "name": "n"}),
        ),
        (
            Kind::Agent,
            json!({"manage": {"place": {"cwd": "/w"}, "call": {"set_goal": {"goal": "g"}}}}),
            "agent/set_goal",
            json!({"session": 5, "once": "o", "cwd": "/w", "goal": "g"}),
        ),
    ] {
        assert_eq!(sent(&call(kind, 5, &call_json, Some("o"))), (method.to_owned(), params));
    }
}

#[test]
fn every_method_reads_as_a_call_that_goes_by_it_again() {
    for verb in VERBS {
        let (method, params) = sent(&call(verb.kind, 7, &nested(verb), Some("o")));
        assert_eq!(method, verb.method, "{verb:?}");
        assert_eq!(params["session"], 7);
        let read = came(&method, &params).unwrap();
        assert_eq!(sent(&read), (method, params), "{verb:?}");
    }
}

#[test]
fn a_call_that_came_goes_on_as_the_same_params() {
    for verb in VERBS {
        let params = json!({"goal": "g", "session": 1, "folder": "/w", "once": "k", "styles": null});
        let read = came(verb.method, &params).unwrap();
        let body = Message::Call {
            id: 1,
            call: read.clone(),
        }
        .to_body()
        .unwrap();
        assert!(
            matches!(Incoming::read(&body), Incoming::Call { call: Ok(again), .. } if again == read),
            "{verb:?}: {}",
            String::from_utf8_lossy(&body)
        );
    }
}

#[test]
fn a_method_stands_for_two_calls_only_where_the_settings_of_two_agents_meet() {
    let mut names: Vec<&str> = VERBS.iter().map(|verb| verb.method).collect();
    names.sort_unstable();
    let twice: Vec<&str> = (names.windows(2))
        .filter_map(|pair| match pair {
            [one, other] if one == other => Some(*one),
            _ => None,
        })
        .collect();
    assert_eq!(
        twice,
        [
            "session/set_effort",
            "session/set_mode",
            "session/state",
            "session/state"
        ]
    );
}

#[test]
fn a_call_without_its_session_is_broken_and_one_nobody_knows_is_unknown() {
    assert!(
        came("session/send", &json!({"message": {}}))
            .unwrap_err()
            .is(refusal::MALFORMED)
    );
    assert!(
        matches!(came("session/dance", &json!({"session": 1})), Ok(Call::Unknown(name)) if name == "session/dance")
    );
}

/// What the client hears of `verb` where the session replied `nested`, and the result or the refusal on the way.
fn over_the_wire(verb: &Verb, nested: &Value) -> (Reply, Reply) {
    let told = verb.told(Reply::Answer(Some(content(nested)))).unwrap();
    let heard = match &told {
        Reply::Fields(fields) => verb.answered(fields).unwrap(),
        Reply::Refused(why) => verb.refused(why.clone()),
        other => panic!("{other:?}"),
    };
    (told, heard)
}

#[test]
fn an_answer_is_its_fields_on_the_wire_and_the_reply_again_behind_it() {
    for verb in VERBS {
        let carried = match verb.told {
            Told::Nothing => Value::Null,
            Told::Whether(_) => json!({"ok": null}),
            _ => json!({"a": 1}),
        };
        let carried = match (verb.fallible, verb.told) {
            (true, Told::Whether(_)) => Some(carried),
            (true, _) => Some(json!({"ok": carried})),
            (false, Told::Nothing) => None,
            (false, _) => Some(carried),
        };
        let mut variants = verb.reply.rsplit('.');
        let last = variants.next().unwrap();
        let reply = carried.map_or_else(|| json!(last), |carried| json!({last: carried}));
        let reply = variants.fold(reply, |reply, outer| json!({outer: reply}));
        let (told, heard) = over_the_wire(verb, &reply);
        let Reply::Fields(fields) = told else {
            panic!("{verb:?} told {told:?}");
        };
        assert!(fields.text().starts_with('{'), "{verb:?}: {}", fields.text());
        let Reply::Answer(Some(heard)) = heard else {
            panic!("{verb:?}");
        };
        assert_eq!(heard.read::<Value>().unwrap(), reply, "{verb:?}");
    }
}

#[test]
fn what_the_agent_refused_is_an_error_with_its_own_in_it() {
    let send = Verb::named("session/send").unwrap();
    let refused = json!({"sent": {"error": {"path": {"text": "no prompt now"}}}});
    let (told, heard) = over_the_wire(send, &refused);
    let Reply::Refused(why) = told else {
        panic!("{told:?}");
    };
    assert!(why.is(refusal::FAILED));
    assert_eq!(why.reason, "no prompt now");
    assert_eq!(heard, Reply::Answer(Some(content(&refused))));

    let mode = (VERBS.iter())
        .find(|verb| verb.method == "session/set_mode" && verb.kind == Kind::Agent)
        .unwrap();
    let (told, heard) = over_the_wire(mode, &json!({"refused": "not this mode"}));
    assert!(matches!(told, Reply::Refused(why) if why.is(refusal::FAILED) && why.reason == "not this mode"));
    assert_eq!(
        heard,
        Reply::Answer(Some(content(&json!({"refused": "not this mode"}))))
    );

    let gone = Reply::refused_as(refusal::GONE, "x");
    assert_eq!(send.told(gone.clone()).unwrap(), gone);
    assert_eq!(send.refused(Refusal::coded(refusal::GONE, "x")), gone);
}

#[test]
fn a_session_that_ended_is_gone_where_its_answer_would_be_the_fields_of_nothing() {
    let open = Verb::named("feed/open").unwrap();
    let told = open
        .told(Reply::Answer(Some(content(&json!({"opened": null})))))
        .unwrap();
    assert!(matches!(told, Reply::Refused(why) if why.is(refusal::GONE)));
    let settings = Verb::named("session/settings").unwrap();
    let told = settings
        .told(Reply::Answer(Some(content(&json!({"settings": null})))))
        .unwrap();
    assert_eq!(told, Reply::Fields(content(&json!({"settings": null}))));
}

#[test]
fn where_a_prompt_went_crosses_whole_by_every_method_that_sends_one() {
    let ended = json!({"error": "ended"});
    for (name, own) in [("session/send", "sent"), ("session/steer", "steered")] {
        let verb = Verb::named(name).unwrap();
        for (reply, fields) in [
            (json!({"sent": {"ok": 3}}), json!({"turn": 3})),
            (json!({"steered": {"ok": "m"}}), json!({"message": "m"})),
        ] {
            let (told, heard) = over_the_wire(verb, &reply);
            assert_eq!(told, Reply::Fields(content(&fields)), "{name}");
            assert_eq!(heard, Reply::Answer(Some(content(&reply))), "{name}");
        }
        for other in ["sent", "steered"] {
            let (told, heard) = over_the_wire(verb, &json!({other: ended}));
            assert!(matches!(told, Reply::Refused(why) if why.is(refusal::FAILED) && why.reason == "ended"));
            assert_eq!(heard, Reply::Answer(Some(content(&json!({own: ended})))));
        }
        let (told, heard) = over_the_wire(verb, &json!("done"));
        assert_eq!(
            told,
            Reply::Fields(content(&json!({}))),
            "it went out, and no more is known"
        );
        let taken = match own {
            "sent" => json!("done"),
            _ => json!({"steered": {"ok": null}}),
        };
        assert_eq!(heard, Reply::Answer(Some(content(&taken))), "{name}");
    }
}

#[test]
fn a_message_without_an_once_is_refused_before_anyone_takes_it() {
    for method in ["session/send", "session/steer"] {
        for params in [
            json!({"session": 1, "message": {}}),
            json!({"session": 1, "once": null, "message": {}}),
            json!({"session": 1, "once": "", "message": {}}),
        ] {
            let refused = came(method, &params).unwrap_err();
            assert!(
                refused.is(refusal::MALFORMED) && refused.reason.contains("once"),
                "{refused:?}"
            );
        }
        assert!(came(method, &json!({"session": 1, "once": "o", "message": {}})).is_ok());
    }
    assert!(came("session/stop", &json!({"session": 1})).is_ok());
}

#[test]
fn a_field_left_out_of_a_result_is_null_and_one_that_says_yes_or_no_must_be_there() {
    let empty = content(&json!({}));
    let settings = Verb::named("session/settings").unwrap();
    let left_out = settings.answered(&empty).unwrap();
    assert_eq!(
        left_out,
        settings.answered(&content(&json!({"settings": null}))).unwrap()
    );
    let whether = VERBS.iter().find(|verb| matches!(verb.told, Told::Whether(_))).unwrap();
    assert!(whether.answered(&empty).is_err());
}
