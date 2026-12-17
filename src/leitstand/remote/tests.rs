use std::sync::Arc;

use super::*;

/// How long a test's call may take.
const WAIT: std::time::Duration = std::time::Duration::from_secs(10);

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
    use crate::server_agents::Way;
    use ide_session::{HandleCall, HandleReply};
    let dir = ide_core::testing::Scratch::new("lr-handle");
    let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = ide_server::Hub::new("9.9.9", |_| {});
    let heard = Arc::new(Heard::default());
    hub.set_factory(heard.clone());
    ide_server::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
    let client = Arc::new(ide_server::Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap());
    let link = sessions::Factory { client, map: None };
    let background = HandleCall::Background("toolu_1".into());
    assert_eq!(link.handle(7, &background, WAIT), Some(HandleReply::Done));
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
fn a_command_of_an_orders_session_goes_to_the_factory_under_its_number_there() {
    use crate::server_agents::Way;
    let heard = Arc::new(Heard::default());
    let (_dir, client) = factory_client("lr-command", heard.clone());
    let link = sessions::Factory { client, map: None };
    assert!(!link.keeps_ids(), "the factory runs no command at most once");
    let _ = link.plain(9, &ide_session::Command::State, WAIT);
    let call: Call = serde_json::from_str(&heard.0.lock().unwrap()[0]).unwrap();
    assert!(
        matches!(call, Call::Session(9, ide_session::Command::State)),
        "{call:?}"
    );
}

#[test]
fn a_factory_without_an_answer_gives_the_handle_none_and_runs_no_such_session() {
    use crate::server_agents::Way;
    use ide_session::HandleCall;
    let (_dir, client) = factory_client("lr-silent", Arc::new(Silent));
    let link = sessions::Factory { client, map: None };
    assert_eq!(link.handle(1, &HandleCall::Background("toolu_3".into()), WAIT), None);
    assert_eq!(
        link.plain(1, &ide_session::Command::State, WAIT).err(),
        Some(ide_ui_agent::Unreached::Gone)
    );
}

#[test]
fn the_factorys_sessions_lie_between_the_apps_and_the_servers_agents() {
    assert!(sessions::is_factory(SessionId::new(FACTORY_SESSIONS + 1)));
    assert!(!sessions::is_factory(SessionId::new(7)));
    assert!(!sessions::is_factory(SessionId::new(ide_wire::SERVER_SESSIONS + 1)));
    assert!(!sessions::is_host_factory(SessionId::new(FACTORY_SESSIONS + 1)));
    assert!(sessions::is_host_factory(hosts::session_of(2, 5)));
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
fn a_call_names_the_folder_that_decides_its_server_and_without_one_the_app_keeps_the_orders() {
    let cx = AppContext::default();
    let here = PathBuf::from("/work/app");
    let order = ide_factory::OrderId("o1".into());
    assert_eq!(root_of(&Call::Attach(here.clone())), Some(here.as_path()));
    assert_eq!(root_of(&Call::Detail(here.clone(), order)), Some(here.as_path()));
    assert_eq!(root_of(&Call::Running), None);
    assert_eq!(root_of(&settings_call()), None, "the defaults are no folder's");
    assert!(!served(&cx), "a test binary has no server app");
    assert!(!served_for(&cx, &Call::Panel(here.clone())));
    assert!(!served_for(&cx, &Call::Running));
    assert!(!served_at(&cx, &here));
}

#[test]
fn without_a_server_a_call_has_no_answer_and_its_coming_and_going_changes_nothing() {
    let cx = AppContext::default();
    let here = PathBuf::from("/work/app");
    assert!(matches!(
        read::<serde_json::Value>(&cx, &Call::Panel(here.clone())),
        Read::Waiting
    ));
    tell(&cx, &Call::Attach(here));
    connected(&cx);
    lost(&cx);
    send_settings(&cx);
    asked(&cx, 1, "{}".into());
    heard(&cx, "not an event");
    assert!(shown(&cx).is_empty(), "no window shows a folder");
    assert!(cx.leitstand_runtime().remote().hosts().connected(&cx).is_empty());
}

#[test]
fn a_remote_workspace_without_the_server_there_says_why_its_orders_cannot_run() {
    let dir = ide_core::testing::Scratch::new("lr-why-not");
    let workspace = crate::remote::testing::Workspace::new(dir.path(), "/srv/app");
    assert!(why_not(&workspace.remote.base).is_some_and(|why| !why.is_empty()));
    assert_eq!(why_not(Path::new("/work/app")), None, "a folder of this Mac");
    assert!(!is_remote(Path::new("/work/app")));
    assert!(!runs_orders(&workspace.remote.base), "no server there");
}
