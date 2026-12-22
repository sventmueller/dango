use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use ide_session::Prompt;
use ide_wire::capability::{ORDERS, PHONE};
use ide_wire::{ClientKind, Content, Endpoint, Reply};

use super::*;
use crate::factory::Factory;
use crate::hub::Ending;
use crate::{Client, serve};

const WAIT: Duration = Duration::from_secs(30);

type Orders = Box<dyn FnOnce(Vec<String>) + Send>;

/// A factory that hands the questions for its running orders and the names of its calls to the test.
struct Asked {
    orders: Sender<Orders>,
    calls: Sender<String>,
}

impl Factory for Asked {
    fn call(&self, call: ide_leitstand::wire::Call, answer: crate::factory::Answer) {
        let _ = self.calls.send(serde_json::to_string(&call).unwrap());
        answer(None);
    }

    fn client_left(&self, _: u64) {}

    fn running(&self, answer: Orders) {
        let _ = self.orders.send(answer);
    }

    fn running_in(&self, _: PathBuf, answer: Orders) {
        let _ = self.orders.send(answer);
    }
}

fn asked(hub: &Hub) -> (Receiver<Orders>, Receiver<String>) {
    let (orders, asks) = mpsc::channel();
    let (calls, called) = mpsc::channel();
    hub.set_factory(Arc::new(Asked { orders, calls }));
    (asks, called)
}

#[test]
fn an_agents_thread_that_does_not_answer_keeps_the_server() {
    let hub = Hub::new("9.9.9", |_| {});
    let patience = hub.agents().patience();
    hub.agents().set_patience(Duration::from_millis(20));
    let held = hub.agents().hold();
    let running = hub.everything_running();
    assert!(
        running.unknown && !running.is_idle(),
        "no answer is not idle (E454): {running:?}"
    );
    assert!(hub.reserve_restart().is_err_and(|running| running.unknown));
    assert!(
        hub.gate().try_enter().is_some(),
        "a restart that does not happen lets work in again"
    );
    drop(held);
    hub.agents().set_patience(patience);
    assert!(hub.everything_running().is_idle());
    assert_eq!(hub.reserve_restart(), Ok(()));
    assert!(
        hub.gate().try_enter().is_none(),
        "nothing begins between the look and the end"
    );
}

#[test]
fn a_factory_that_does_not_answer_keeps_the_server() {
    let hub = Hub::new("9.9.9", |_| {});
    let (asks, _called) = asked(&hub);
    // The factory goes away with the question unanswered.
    drop(asks);
    assert!(hub.everything_running().unknown);
    assert!(hub.reserve_restart().is_err_and(|running| running.unknown));
    assert_eq!(hub.orders_running_in(std::path::Path::new("/app")), None);
}

#[test]
fn a_restart_waits_for_work_that_begins_and_work_for_the_restart() {
    let gate = Gate::default();
    let begins = gate.enter();
    assert!(
        gate.reserve(Instant::now()).is_none(),
        "work that begins now may run in a moment"
    );
    assert!(!gate.is_quiet(Instant::now()));
    drop(begins);
    let reserved = gate.reserve(Instant::now()).expect("nothing begins");
    assert!(gate.try_enter().is_none());
    assert!(gate.reserve(Instant::now()).is_none(), "one restart at a time");
    let (tell, entered) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let _begins = gate.enter();
            let _ = tell.send(());
        });
        assert!(entered.try_recv().is_err(), "held while the restart is decided");
        drop(reserved);
        entered.recv_timeout(WAIT).expect("let in once it did not happen");
    });
    assert!(gate.is_quiet(Instant::now()));
    gate.close();
    assert!(gate.try_enter().is_none(), "an ending server begins nothing");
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
        assert!(begins_work(&begins), "{begins:?}");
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
        assert!(!begins_work(&passes), "{passes:?}");
    }
}

#[test]
fn what_a_client_hears_tells_unknown_from_idle() {
    let status = || Hub::new("9.9.9", |_| {}).status();
    let unknown = Running {
        unknown: true,
        ..Running::default()
    };
    let told = unknown.told_in(status());
    assert_eq!((told.running.clone(), told.unknown), (Vec::new(), true));
    assert!(!told.is_idle());
    let some = Running {
        names: vec!["Fix".into()],
        unknown: true,
    };
    let told = some.told_in(status());
    assert_eq!(told.running, ["Fix"], "what is known is told");
    assert!(told.unknown);
    assert!(Running::default().told_in(status()).is_idle());
}

#[test]
fn a_call_held_by_a_restart_runs_once_the_server_stays_and_never_once_it_goes() {
    let dir = ide_core::testing::Scratch::new("gate");
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let (ended, end) = mpsc::channel();
    let hub = Hub::new("9.9.9", move |ending| {
        let _ = ended.send(ending);
    });
    let (asks, called) = asked(&hub);
    serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
    let restarts = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let works = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    std::thread::scope(|scope| {
        let restart = scope.spawn(|| restarts.call(Call::Restart { if_idle: true }, WAIT));
        // The question for the orders comes once the restart is reserved.
        let answer = asks.recv_timeout(WAIT).expect("the factory is asked");
        let work = scope.spawn(|| works.addon(ORDERS, &ide_leitstand::wire::Call::Running, WAIT));
        assert!(called.try_recv().is_err(), "held while the restart is decided");
        answer(vec!["order".into()]);
        let Ok(Err(crate::CallError::Refused(why))) = restart.join() else {
            panic!("it does not restart");
        };
        assert!(why.is(refusal::IN_USE), "{why:?}");
        assert_eq!(why.detail::<Vec<String>>(refusal::WORK), Some(vec!["order".to_owned()]));
        assert_eq!(
            called.recv_timeout(WAIT).as_deref(),
            Ok(r#"{"method":"running"}"#),
            "it was not lost"
        );
        assert!(matches!(work.join(), Ok(Err(crate::AskError::Refused(why))) if why.is(refusal::GONE)));
        assert!(end.try_recv().is_err());

        let restart = scope.spawn(|| restarts.call(Call::Restart { if_idle: true }, WAIT));
        asks.recv_timeout(WAIT).expect("the factory is asked")(Vec::new());
        assert!(matches!(restart.join(), Ok(Ok(Reply::Done))));
        assert_eq!(end.recv_timeout(WAIT), Ok(Ending::Restart));
    });
    assert!(
        hub.gate().try_enter().is_none(),
        "what comes now waits for the next server"
    );
    assert!(called.try_recv().is_err());
}

#[test]
fn the_status_tells_at_once_what_is_known_while_a_call_and_the_agents_are_under_way() {
    let hub = Hub::new("9.9.9", |_| {});
    let (asks, _called) = asked(&hub);
    let begins = hub.gate().try_enter().expect("nothing holds work back");
    let held = hub.agents().hold();
    let from = Instant::now();
    let running = std::thread::scope(|scope| {
        scope.spawn(move || asks.recv_timeout(WAIT).expect("the factory is asked")(vec!["order".into()]));
        hub.everything_running()
    });
    assert!(from.elapsed() < LOOK, "it does not wait for the calls of others (E472)");
    assert_eq!(running.names, ["order"], "what is known is told");
    assert!(running.unknown && !running.is_idle());
    drop((begins, held));
}
