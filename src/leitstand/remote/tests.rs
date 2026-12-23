use std::sync::Arc;
use std::time::Duration;

use ide_server::factory::OnSession;
use ide_session::SessionId;
use ide_wire::FACTORY_SESSIONS;
use serde::Serialize;

use super::*;

/// How long a test's call may take.
const WAIT: Duration = Duration::from_secs(10);

fn services() -> crate::leitstand::services::LeitstandServices {
    crate::leitstand::services::LeitstandServices {
        secrets: Arc::new(ide_secrets::Memory::default()),
        back: crate::window::Back::unbound(),
    }
}

#[test]
fn a_question_for_an_unknown_harness_has_no_answer() {
    assert_eq!(answer(&services(), Ask::Account("no-such-agent".into())), None);
}

#[test]
fn an_account_answer_crosses_as_the_json_the_server_reads() {
    let answered = answer(&services(), Ask::Account("claude".into())).unwrap();
    assert!(answered.read::<Option<Account>>().is_ok());
}

/// What [`Heard`] heard of its sessions: the number and the call.
type HeardCall = (u64, ide_server::factory::OnSession);

/// A factory that keeps the calls on sessions it hears and answers each call with `reply`.
struct Heard {
    sessions: std::sync::Mutex<Vec<HeardCall>>,
    reply: Option<Content>,
}

impl Heard {
    fn replying(reply: &impl Serialize) -> Arc<Heard> {
        Arc::new(Heard {
            sessions: std::sync::Mutex::default(),
            reply: Content::of(reply).ok(),
        })
    }
}

impl ide_server::factory::Factory for Heard {
    fn call(&self, _call: ide_leitstand::wire::Call, answer: ide_server::factory::Answer) {
        answer(self.reply.clone());
    }

    fn session(&self, _client: u64, id: u64, call: OnSession, answer: ide_server::factory::Answer) {
        self.sessions.lock().unwrap().push((id, call));
        answer(self.reply.clone());
    }

    fn client_left(&self, _client: u64) {}
}

#[test]
fn the_handle_of_an_orders_session_reaches_the_factory_under_its_number() {
    use crate::server_agents::Way;
    use ide_session::{HandleCall, HandleReply};
    let heard = Heard::replying(&HandleReply::Done);
    let (_dir, client) = factory_client("lr-handle", heard.clone());
    let link = sessions::Factory { client, map: None };
    let background = HandleCall::Background("toolu_1".into());
    let id = FACTORY_SESSIONS + 7;
    assert_eq!(link.handle(id, &background, WAIT), Some(HandleReply::Done));
    let calls = heard.sessions.lock().unwrap();
    assert!(
        matches!(&calls[..], [(number, OnSession::Handle(call))] if *number == id && **call == background),
        "{calls:?}"
    );
}

#[test]
fn a_command_of_an_orders_session_comes_twice_and_runs_once() {
    use crate::server_agents::Way;
    use ide_server::SessionOutcome;
    use ide_session::{Command, Reply};
    let heard = Heard::replying(&Reply::Done);
    let (_dir, client) = factory_client("lr-once", heard.clone());
    let link = sessions::Factory { client, map: None };
    assert!(link.runs_once());
    for _ in 0..2 {
        let outcome = link.once(FACTORY_SESSIONS + 9, "o-1", &Command::StopTurn, WAIT);
        assert!(
            matches!(outcome, Some(SessionOutcome::Answered(Reply::Done))),
            "{outcome:?}"
        );
    }
    assert_eq!(heard.sessions.lock().unwrap().len(), 1);
}

/// A factory that answers every call with nothing.
struct Silent;

impl ide_server::factory::Factory for Silent {
    fn call(&self, _call: ide_leitstand::wire::Call, answer: ide_server::factory::Answer) {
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
fn a_factorys_session_has_its_servers_number_there() {
    let own = SessionId::new(FACTORY_SESSIONS + 5);
    assert_eq!(sessions::there(own), own.get(), "the own server's number is the tabs'");
    let elsewhere = ide_server_sessions::numbers::session_of(2, own.get());
    assert_eq!(sessions::there(elsewhere), own.get(), "a machine's number is its own");
}

#[test]
fn no_answer_to_a_start_means_no_server() {
    use ide_session::LaunchError;
    let id = FACTORY_SESSIONS + 4;
    assert_eq!(sessions::started(Some(Ok(id))), Ok(SessionId::new(id)));
    let refused = LaunchError::Untrusted("trust it".into());
    assert_eq!(sessions::started(Some(Err(refused.clone()))), Err(refused));
    assert!(matches!(sessions::started(None), Err(LaunchError::Start(_))));
}

#[test]
fn without_a_server_app_the_app_keeps_the_orders_and_no_server_comes_or_goes() {
    let cx = AppContext::default();
    let here = Path::new("/work/app");
    assert!(!served(&cx), "a test binary has no server app");
    assert!(!served_at(&cx, here));
    assert!(route(&cx, here).is_none());
    connected(&cx);
    lost(&cx);
    send_settings(&cx);
    heard(&cx, &Content::of("not an event").unwrap());
    assert!(shown(&cx).is_empty(), "no window shows a folder");
    assert!(cx.leitstand_runtime().remote().hosts().connected(&cx).is_empty());
}

#[test]
fn a_remote_workspace_without_the_server_there_says_why_its_orders_cannot_run() {
    let dir = ide_core::testing::Scratch::new("lr-why-not");
    let workspace = ide_remote_testing::Workspace::new(dir.path(), "/srv/app");
    assert!(why_not(&workspace.remote.base).is_some_and(|why| !why.is_empty()));
    assert_eq!(why_not(Path::new("/work/app")), None, "a folder of this Mac");
    assert!(!is_remote(Path::new("/work/app")));
    assert!(!runs_orders(&workspace.remote.base), "no server there");
}
