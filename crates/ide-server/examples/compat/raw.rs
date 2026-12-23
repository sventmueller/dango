//! A client in plain JSON, as someone else may write one: what it says wrong is refused with a code, and the connection
//! goes on.

use std::io::{BufReader, Write};

use ide_process::framing;
use ide_wire::capability::{ORDERS, TERMINALS};
use ide_wire::{Endpoint, PROTOCOL, refusal};
use serde_json::{Value, json};

use crate::relay::Lacks;
use crate::{Done, WAIT, doing, passed};

/// Methods no build knows, of no subject and of an add-on.
pub(crate) const UNHEARD_OF: [&str; 2] = ["garden/water", "orders/water"];

/// Checks the refusals of the server at `endpoint`; with `lacks`, a server that does not know a method refuses that one
/// too.
pub(crate) fn refusals(endpoint: &Endpoint, lacks: &Lacks) -> Done {
    let hello = |protocol: u32| {
        json!({"kind": "cli", "version": "1", "protocols": {"oldest": protocol, "newest": protocol},
               "capabilities": ["org.example.holograms"], "songs": 3})
    };
    let calls = [("connection/hello", hello(PROTOCOL + 90))];
    let said = talk(endpoint, &calls)?;
    expect(&said, 0, Some(refusal::NO_COMMON_PROTOCOL))?;
    passed("is refused in a protocol the server does not speak");

    let calls = [
        ("connection/hello", hello(PROTOCOL)),
        (UNHEARD_OF[0], json!({"plant": 7})),
        ("server/status", json!({"songs": 3})),
        ("terminal/resize", json!({"terminal": "seven"})),
    ];
    // What the server does not offer is not for anyone to call.
    let offered = *lacks != Lacks::Server(TERMINALS.into());
    let calls = calls.get(..if offered { 4 } else { 3 }).unwrap_or_default();
    let said = talk(endpoint, calls)?;
    expect(&said, 0, None)?;
    expect(&said, 1, Some(refusal::UNKNOWN))?;
    if *lacks != Lacks::Method("server/status".into()) {
        expect(&said, 2, None)?;
    }
    if offered {
        expect(&said, 3, Some(unreadable("terminal/resize", lacks)))?;
    }
    passed("is refused with a code and goes on");
    if *lacks == Lacks::Server(ORDERS.into()) {
        return Ok(());
    }
    let calls = [
        ("connection/hello", hello(PROTOCOL)),
        (UNHEARD_OF[1], json!({"plant": 7})),
        (UNHEARD_OF[1], json!({"plant": 7, "once": "raw-1"})),
        ("orders/command", json!({"folder": 7})),
        ("orders/command", json!({"folder": 7, "once": "raw-2"})),
    ];
    let said = talk(endpoint, &calls)?;
    for at in 1..=2 {
        expect(&said, at, Some(refusal::UNKNOWN))?;
    }
    for at in 3..=4 {
        expect(&said, at, Some(unreadable("orders/command", lacks)))?;
    }
    passed("is refused by an add-on as by the core");
    Ok(())
}

/// The code of a call of `method` whose params nobody can read.
fn unreadable(method: &str, lacks: &Lacks) -> &'static str {
    match lacks {
        Lacks::Method(lacking) if lacking == method => refusal::UNKNOWN,
        _ => refusal::MALFORMED,
    }
}

/// The answers to `calls`, made one after the other on a connection of their own.
fn talk(endpoint: &Endpoint, calls: &[(&str, Value)]) -> Done<Vec<Value>> {
    let mut stream = endpoint.connect().map_err(doing("connecting"))?;
    stream.set_read_timeout(Some(WAIT)).map_err(doing("the stream"))?;
    let mut reader = BufReader::new(stream.try_clone().map_err(doing("the stream"))?);
    let mut answers = Vec::new();
    for (id, (method, params)) in calls.iter().enumerate() {
        let call = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        stream
            .write_all(&framing::frame(call.to_string().as_bytes()))
            .map_err(doing(method))?;
        loop {
            let body = framing::read(&mut reader).map_err(doing(method))?;
            let body = body.ok_or_else(|| format!("{method}: the server hung up"))?;
            let said: Value = serde_json::from_slice(&body).map_err(doing(method))?;
            if said["id"] == id {
                answers.push(said);
                break;
            }
        }
    }
    Ok(answers)
}

fn expect(said: &[Value], at: usize, code: Option<&str>) -> Done {
    let answer = said.get(at).unwrap_or(&Value::Null);
    if answer["error"]["data"]["code"].as_str() == code && (code.is_some() || answer.get("result").is_some()) {
        return Ok(());
    }
    Err(format!("the server says {answer}, not {}", code.unwrap_or("a result")))
}
