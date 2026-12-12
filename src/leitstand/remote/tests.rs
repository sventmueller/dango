use std::sync::Arc;

use super::*;

fn services() -> crate::host::LeitstandServices {
    crate::host::LeitstandServices {
        secrets: Arc::new(ide_secrets::Memory::default()),
    }
}

#[test]
fn a_question_for_an_unknown_harness_has_no_answer() {
    assert_eq!(answer(&services(), Ask::Account("no-such-agent".into())), None);
}

#[test]
fn an_account_answer_crosses_as_the_json_the_server_reads() {
    let answered = answer(&services(), Ask::Account("claude".into())).unwrap();
    assert!(serde_json::from_str::<Option<Account>>(&answered).is_ok());
}

#[test]
fn the_tabs_number_the_factorys_sessions_apart_from_the_app_and_the_servers_agents() {
    const { assert!(FACTORY_SESSIONS < ide_wire::SERVER_SESSIONS) };
    assert_eq!(sessions::there(SessionId::new(FACTORY_SESSIONS + 7)), 7);
}

/// A factory that keeps the calls it hears and answers each handle call with `Done`.
#[derive(Default)]
struct Heard(std::sync::Mutex<Vec<String>>);

impl ide_server::factory::Factory for Heard {
    fn call(&self, _client: u64, call: String, answer: Box<dyn FnOnce(Option<String>) + Send>) {
        self.0.lock().unwrap().push(call);
        answer(serde_json::to_string(&Some(ide_session::HandleReply::Done)).ok());
    }

    fn client_left(&self, _client: u64) {}
}

#[test]
fn the_handle_of_an_orders_session_forwards_its_calls_to_the_factory() {
    use ide_session::{HandleCall, HandleLink, HandleReply};
    let dir = ide_core::testing::Scratch::new("lr-handle");
    let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = ide_server::Hub::new("9.9.9", |_| {});
    let heard = Arc::new(Heard::default());
    hub.set_factory(heard.clone());
    ide_server::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
    let client = Arc::new(ide_server::Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap());
    let link = sessions::FactoryHandle { client, id: 7 };
    let background = HandleCall::Background("toolu_1".into());
    assert_eq!(link.call(background.clone()), Some(HandleReply::Done));
    let calls = heard.0.lock().unwrap().clone();
    let call: Call = serde_json::from_str(&calls[0]).unwrap();
    assert!(
        matches!(call, Call::Handle(7, ref sent) if *sent == background),
        "the server's number of the session and the call: {call:?}"
    );
}

/// A factory that answers every call with nothing.
struct Silent;

impl ide_server::factory::Factory for Silent {
    fn call(&self, _client: u64, _call: String, answer: Box<dyn FnOnce(Option<String>) + Send>) {
        answer(None);
    }

    fn client_left(&self, _client: u64) {}
}

/// A served hub with `factory` and a Mac client of it.
fn factory_client(
    name: &str,
    factory: Arc<dyn ide_server::factory::Factory>,
) -> (ide_core::testing::Scratch, Arc<ide_server::Client>) {
    let dir = ide_core::testing::Scratch::new(name);
    let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = ide_server::Hub::new("9.9.9", |_| {});
    hub.set_factory(factory);
    ide_server::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
    let client = ide_server::Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap();
    (dir, Arc::new(client))
}

#[test]
fn a_later_handle_call_answers_off_the_main_thread() {
    use ide_session::{HandleCall, HandleLink, HandleReply};
    let heard = Arc::new(Heard::default());
    let (_dir, client) = factory_client("lr-later", heard.clone());
    let link = sessions::FactoryHandle { client, id: 9 };
    let (tell, answered) = std::sync::mpsc::channel();
    link.call_then(
        HandleCall::Background("toolu_2".into()),
        Box::new(move |reply| {
            let _ = tell.send(reply);
        }),
    );
    let reply = answered.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    assert_eq!(reply, Some(HandleReply::Done));
    let call: Call = serde_json::from_str(&heard.0.lock().unwrap()[0]).unwrap();
    assert!(matches!(call, Call::Handle(9, _)), "{call:?}");
}

#[test]
fn a_factory_without_an_answer_gives_the_handle_none() {
    use ide_session::{HandleCall, HandleLink};
    let (_dir, client) = factory_client("lr-silent", Arc::new(Silent));
    let link = sessions::FactoryHandle { client, id: 1 };
    assert_eq!(link.call(HandleCall::Background("toolu_3".into())), None);
}

#[test]
fn a_started_session_takes_the_tabs_number_and_no_answer_means_no_server() {
    use ide_session::LaunchError;
    assert_eq!(sessions::started(Some(Ok(4))), Ok(SessionId::new(FACTORY_SESSIONS + 4)));
    let refused = LaunchError::Untrusted("trust it".into());
    assert_eq!(sessions::started(Some(Err(refused.clone()))), Err(refused));
    assert!(matches!(sessions::started(None), Err(LaunchError::Start(_))));
}

#[test]
fn a_delta_lays_onto_the_sessions_copy_and_anything_else_is_no_batch() {
    use std::collections::HashMap;

    use ide_session::{Batch, Delta, Reply};
    use ide_thread::{Thread, ThreadId};
    let session = SessionId::new(FACTORY_SESSIONS + 1);
    let mut copies = HashMap::new();
    assert!(matches!(
        sessions::laid_onto(&mut copies, session, Reply::Done),
        Reply::Batch(None)
    ));
    assert!(copies.is_empty(), "a reply that is no delta keeps no copy");
    assert!(matches!(
        sessions::laid_onto(&mut copies, session, Reply::Delta(None)),
        Reply::Batch(None)
    ));
    assert!(copies.contains_key(&session), "the copy waits for the first delta");
    let thread = Thread::new(ThreadId::new(), "claude", "/w");
    let whole = Delta::Whole(Batch {
        thread: Arc::new(thread.clone()),
        changes: Vec::new(),
        signals: Vec::new(),
    });
    let Reply::Batch(Some(batch)) = sessions::laid_onto(&mut copies, session, Reply::Delta(Some(whole))) else {
        panic!("a delta is a batch");
    };
    assert_eq!(batch.thread.id(), thread.id());
    assert_eq!(copies[&session].id(), thread.id());
    assert_eq!(copies[&session].agent(), "claude");
}
