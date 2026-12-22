#![no_main]

use ide_wire::{Call, Incoming, Message, OLDEST_PROTOCOL, PROTOCOL, negotiate, refusal};
use libfuzzer_sys::fuzz_target;
use serde_json::{Map, Value, json};

// Whatever JSON stands in a request's place, the server reads a call that reads back as itself, or has the request's id
// to say why not, so a newer client never waits for an answer.
fuzz_target!(|data: &[u8]| {
    let Ok(Value::Object(request)) = serde_json::from_slice::<Value>(data) else {
        return;
    };
    let mut body: Map<String, Value> = request;
    if !body.get("method").is_some_and(Value::is_string) {
        return;
    }
    body.insert("jsonrpc".to_owned(), json!("2.0"));
    body.insert("id".to_owned(), json!(7));
    body.remove("error");
    let body = Value::Object(body).to_string().into_bytes();
    let call = match Incoming::read(&body) {
        Incoming::Call { id: 7, call: Ok(call) } => call,
        Incoming::Call { id: 7, call: Err(why) } => {
            assert!(!why.code.is_empty(), "{why:?}");
            return;
        }
        // Nested as deep as JSON may be, it is too deep inside a message.
        Incoming::Invalid(why) if why.is(refusal::NO_JSON) => return,
        other => panic!("a request read as {other:?}"),
    };
    // A call this build does not know has only its name left to refuse it by.
    if matches!(call, Call::Unknown(_)) {
        return;
    }
    let written = Message::Call {
        id: 7,
        call: call.clone(),
    }
    .to_body()
    .expect("a call this build read");
    let read = Incoming::read(&written);
    assert!(
        matches!(&read, Incoming::Call { id: 7, call: Ok(read) } if *read == call),
        "{read:?}"
    );
    if let Call::Hello(hello) = &call
        && let Ok(protocol) = negotiate(hello)
    {
        let spoken = hello.protocols.oldest..=hello.protocols.newest;
        assert!((OLDEST_PROTOCOL..=PROTOCOL).contains(&protocol) && spoken.contains(&protocol));
    }
});
