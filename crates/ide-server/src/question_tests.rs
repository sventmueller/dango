//! The questions the server asks the Macs connected at its socket, and what it hears where one does not answer.

use std::sync::Arc;
use std::time::Duration;

use ide_companion::wire::WindowEvent;
use ide_wire::{ClientKind, Content, Endpoint, capability};

use crate::{Client, Hub};

/// How long one client may take to answer.
const WAIT: Duration = Duration::from_secs(2);

fn server(name: &str) -> (ide_core::testing::Scratch, Endpoint, Arc<Hub>) {
    let dir = ide_core::testing::Scratch::new(name);
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = Hub::new("9.9.9", |_| {});
    crate::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
    (dir, endpoint, hub)
}

/// A Mac client that answers every question with `answer`, from a thread of its own as the app does.
fn answering(endpoint: &Endpoint, answer: Option<Content>) -> Arc<Client> {
    let client = Arc::new(Client::connect(endpoint, ClientKind::Mac, "1").unwrap());
    let replier = Arc::downgrade(&client);
    client.on_question(move |question| {
        if let Some(client) = replier.upgrade() {
            client.answer(&question, answer.clone());
        }
    });
    client
}

fn until_greeted(hub: &Hub, macs: usize) {
    ide_core::testing::eventually(WAIT, "the Macs greeted", || {
        hub.connected().with_windows().len() >= macs
    });
}

fn asked() -> Content {
    let asked = WindowEvent::Diagnostics {
        root: "/w".into(),
        path: None,
    };
    Content::of(&asked).unwrap()
}

#[test]
fn without_a_client_nobody_answers() {
    let (_dir, _endpoint, hub) = server("ask-alone");
    assert_eq!(hub.connected().ask_windows(capability::WINDOW, &asked(), WAIT), None);
}

#[test]
fn a_client_answers_from_a_thread_of_its_own() {
    let (_dir, endpoint, hub) = server("ask-answered");
    let known = Content::of("known").unwrap();
    let _client = answering(&endpoint, Some(known.clone()));
    until_greeted(&hub, 1);
    let answer = hub.connected().ask_windows(capability::WINDOW, &asked(), WAIT);
    assert_eq!(answer, Some(known));
}

#[test]
fn a_client_that_does_not_answer_in_time_is_given_up() {
    let (_dir, endpoint, hub) = server("ask-silent");
    let _client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    until_greeted(&hub, 1);
    let started = std::time::Instant::now();
    assert_eq!(hub.connected().ask_windows(capability::WINDOW, &asked(), WAIT), None);
    assert!(started.elapsed() >= WAIT, "it waited for the client");
}

#[test]
fn a_client_without_an_answer_passes_the_question_to_the_next() {
    let (_dir, endpoint, hub) = server("ask-next");
    let _first = answering(&endpoint, Some(Content::of("older").unwrap()));
    until_greeted(&hub, 1);
    let _second = answering(&endpoint, None);
    until_greeted(&hub, 2);
    let answer = hub.connected().ask_windows(capability::WINDOW, &asked(), WAIT);
    assert_eq!(answer, Some(Content::of("older").unwrap()));
}
