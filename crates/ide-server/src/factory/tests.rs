use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_wire::{Call, ClientKind, Endpoint, Event, Reply};

use super::*;
use crate::Client;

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
    fn call(&self, client: u64, call: String, answer: Box<dyn FnOnce(Option<String>) + Send>) {
        answer(Some(format!("{client}:{call}")));
    }

    fn client_left(&self, client: u64) {
        self.left.lock().unwrap().push(client);
    }

    fn running(&self, answer: Box<dyn FnOnce(Vec<String>) + Send>) {
        answer(vec!["order".into()]);
    }
}

fn until(what: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !what() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_server_without_a_factory_answers_nothing() {
    let (_dir, endpoint, _hub) = server("factory-none");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let reply = client.call(Call::Factory("\"running\"".into()), WAIT).unwrap();
    assert_eq!(reply, Reply::Answer(None));
}

#[test]
fn the_factory_answers_calls_and_hears_of_clients_leaving() {
    let (_dir, endpoint, hub) = server("factory-echo");
    let echo = Arc::new(Echo::default());
    hub.set_factory(echo.clone());
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let Reply::Answer(Some(text)) = client.call(Call::Factory("x".into()), WAIT).unwrap() else {
        panic!("the factory answers");
    };
    assert!(text.ends_with(":x"));
    drop(client);
    until(|| !echo.left.lock().unwrap().is_empty());
    assert_eq!(echo.left.lock().unwrap().len(), 1, "the factory heard the client leave");
}

#[test]
fn the_factory_asks_a_mac_client_and_takes_no_answer_without_one() {
    let (_dir, endpoint, hub) = server("factory-ask");
    assert_eq!(hub.ask_factory("\"own_choice\""), None);
    assert!(!hub.has_mac_client());
    let client = Arc::new(Client::connect(&endpoint, ClientKind::Mac, "1").unwrap());
    let replier = Arc::downgrade(&client);
    client.on_event(move |event| {
        if let Some(Event::FactoryAsk { id, ask }) = event {
            let replier = replier.clone();
            std::thread::spawn(move || {
                if let Some(client) = replier.upgrade() {
                    let answer = Some(format!("answered {ask}"));
                    let _ = client.call(Call::Answer { id, answer }, WAIT);
                }
            });
        }
    });
    until(|| hub.has_mac_client());
    assert_eq!(hub.ask_factory("q").as_deref(), Some("answered q"));
}

#[test]
fn the_factorys_events_reach_every_client() {
    let (_dir, endpoint, hub) = server("factory-event");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let heard = Arc::new(Mutex::new(Vec::new()));
    let into = Arc::clone(&heard);
    client.on_event(move |event| {
        if let Some(Event::Factory(text)) = event {
            into.lock().unwrap().push(text);
        }
    });
    until(|| hub.has_mac_client());
    hub.factory_event("changed".into());
    until(|| !heard.lock().unwrap().is_empty());
    assert_eq!(*heard.lock().unwrap(), vec!["changed".to_string()]);
}

#[test]
fn the_status_names_what_a_restart_would_end() {
    let (_dir, endpoint, hub) = server("factory-running");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let Reply::Status(idle) = client.call(Call::Status, WAIT).unwrap() else {
        panic!("a status");
    };
    assert_eq!(idle.running, Some(Vec::new()), "an idle server says so");
    hub.set_factory(Arc::new(Echo::default()));
    let Reply::Status(busy) = client.call(Call::Status, WAIT).unwrap() else {
        panic!("a status");
    };
    assert_eq!(busy.running, Some(vec!["order".to_owned()]));
}
