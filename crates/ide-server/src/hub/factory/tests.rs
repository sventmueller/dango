use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::testing::eventually;
use ide_leitstand::wire;
use ide_wire::{Call, ClientKind, Endpoint, Event, Reply};
use serde_json::{Value, json};

use super::*;
use crate::Client;
use crate::factory::Answer;

fn server(name: &str) -> (ide_core::testing::Scratch, Endpoint, Arc<Hub>) {
    let dir = ide_core::testing::Scratch::new(name);
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = Hub::new("9.9.9", |_| {});
    crate::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
    (dir, endpoint, hub)
}

/// A factory that echoes each call and notes the clients that left.
#[derive(Default)]
struct Echo {
    left: Mutex<Vec<u64>>,
}

impl Factory for Echo {
    fn call(&self, call: wire::Call, answer: Answer) {
        answer(Content::of(&call).ok());
    }

    fn client_left(&self, client: u64) {
        self.left.lock().unwrap().push(client);
    }

    fn running(&self, answer: Box<dyn FnOnce(Vec<String>) + Send>) {
        answer(vec!["order".into()]);
    }
}

#[test]
fn a_server_without_a_factory_knows_no_orders() {
    let (_dir, endpoint, hub) = server("factory-none");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    assert!(!client.can(ORDERS), "it does not name what it has not (E481)");
    let asked = client.addon(ORDERS, &wire::Call::Running, WAIT);
    assert!(
        matches!(asked, Err(crate::AskError::Unsupported(_))),
        "the client does not even ask: {asked:?}"
    );
    let refused = hub
        .factory()
        .read(&Content::of(&wire::Call::Running).unwrap())
        .expect_err("no factory reads it");
    assert!(refused.is(ide_wire::refusal::UNKNOWN), "{refused:?}");
}

#[test]
fn a_call_the_factory_does_not_know_or_cannot_read_is_refused_as_every_other() {
    let (_dir, endpoint, hub) = server("factory-strange");
    let ask = |method: &str, params: &Value| {
        let stream = endpoint.connect().unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
        let mut said = |id: u64, method: &str, params: &Value| -> Value {
            let call = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string();
            write!(&stream, "Content-Length: {}\r\n\r\n{call}", call.len()).unwrap();
            let answer = ide_process::framing::read(&mut reader).unwrap().unwrap();
            serde_json::from_slice(&answer).unwrap()
        };
        let hello = json!({"kind": "notebook", "version": "1", "protocols": {"oldest": 6, "newest": 6}});
        said(1, "connection/hello", &hello);
        said(2, method, params)["error"]["data"]["code"].clone()
    };
    let check = |known: &str| {
        for once in [json!(null), json!("a-call")] {
            assert_eq!(ask("orders/water", &json!({"once": once})), "unknown");
            assert_eq!(ask("orders/new", &json!({"folder": 7, "once": once})), known);
        }
    };
    check("unknown");
    hub.set_factory(Arc::new(Echo::default()));
    check("malformed");
}

#[test]
fn the_factory_answers_calls_and_hears_of_clients_leaving() {
    let (_dir, endpoint, hub) = server("factory-echo");
    let echo = Arc::new(Echo::default());
    hub.set_factory(echo.clone());
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let answer = client.addon(ORDERS, &wire::Call::Has("/w/app".into()), WAIT).unwrap();
    let answer: Value = answer.expect("the factory answers").read().unwrap();
    let expected = json!({"method": "has", "params": {"folder": "/w/app"}});
    assert_eq!(answer, expected, "as a value, not as text (E483)");
    drop(client);
    eventually(Duration::from_secs(5), "the client left", || {
        !echo.left.lock().unwrap().is_empty()
    });
    assert_eq!(echo.left.lock().unwrap().len(), 1, "the factory heard the client leave");
}

#[test]
fn the_factory_asks_a_mac_client_and_takes_no_answer_without_one() {
    let (_dir, endpoint, hub) = server("factory-ask");
    let ask = wire::Ask::Account("claude".into());
    assert_eq!(hub.ask_factory(&ask), None);
    assert!(!hub.has_mac_client());
    let client = Arc::new(Client::connect(&endpoint, ClientKind::Mac, "1").unwrap());
    let replier = Arc::downgrade(&client);
    client.on_question(move |question| {
        if let Some(client) = replier.upgrade() {
            client.answer(&question, Some(question.call.clone()));
        }
    });
    eventually(Duration::from_secs(5), "a Mac client", || hub.has_mac_client());
    let answer = hub.ask_factory(&ask).expect("the client answers");
    assert_eq!(answer.read::<wire::Ask>().unwrap(), ask, "the question as it was");
}

#[test]
fn the_factorys_events_reach_every_client() {
    let (_dir, endpoint, hub) = server("factory-event");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let heard = Arc::new(Mutex::new(Vec::new()));
    let into = Arc::clone(&heard);
    client.on_event(move |event| {
        if let Some(Event::Addon { addon, event }) = event {
            into.lock().unwrap().push((addon, event.read::<wire::Event>().unwrap()));
        }
    });
    eventually(Duration::from_secs(5), "a Mac client", || hub.has_mac_client());
    let changed = wire::Event::Changed("/w/app".into());
    hub.factory_event(&changed);
    eventually(Duration::from_secs(5), "the event", || {
        !heard.lock().unwrap().is_empty()
    });
    assert_eq!(*heard.lock().unwrap(), vec![(ORDERS.to_owned(), changed)]);
}

#[test]
fn the_status_names_what_a_restart_would_end() {
    let (_dir, endpoint, hub) = server("factory-running");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let Reply::Status(idle) = client.call(Call::Status, WAIT).unwrap() else {
        panic!("a status");
    };
    assert!(idle.is_idle(), "an idle server says so");
    hub.set_factory(Arc::new(Echo::default()));
    let Reply::Status(busy) = client.call(Call::Status, WAIT).unwrap() else {
        panic!("a status");
    };
    assert_eq!(busy.running, ["order"]);
}
