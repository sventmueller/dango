//! That a secret which is about to lie in a file and an order that reads every file never come together.

use std::collections::BTreeMap;
use std::sync::Mutex;

use ide_connectors::wire::{Program, ServerModel, Service};
use ide_core::testing::{Scratch, scratch, script};
use ide_server_factory::Host;
use splat_i18n::t;

use super::*;
use crate::keeping::Keeping;

/// A factory whose orders the test names.
#[derive(Default)]
struct Orders(Mutex<Vec<String>>);

impl ide_server_factory::Factory for Orders {
    fn call(&self, _: ide_leitstand::wire::Call, answer: crate::factory::Answer) {
        answer(None);
    }

    fn client_left(&self, _: u64) {}

    fn running(&self, answer: Box<dyn FnOnce(Vec<String>) + Send>) {
        answer(self.0.lock().unwrap().clone());
    }
}

/// A server whose secrets lie in files, with its factory.
fn server(name: &str) -> (Scratch, Arc<Hub>, Arc<Orders>) {
    let folder = scratch(name);
    let hub = Hub::new("9.9.9", |_| {});
    let connectors = folder.path().join("connectors");
    stand_in_as(&hub, &connectors, &Arc::default(), Desk::lying_open);
    let orders = Arc::new(Orders::default());
    hub.set_factory(orders.clone());
    (folder, hub, orders)
}

fn set_model(key: Option<&str>) -> Call {
    let model = ServerModel {
        id: "local".into(),
        name: "Local".into(),
        kind: "openai-compatible".into(),
        address: "http://localhost:1/v1".into(),
        model: "m".into(),
    };
    Call::SetModel {
        model,
        key: key.map(str::to_owned),
    }
}

fn keeps_out(hub: &Arc<Hub>) -> bool {
    Host::keeps_codex_out(&**hub)
}

#[test]
fn a_model_key_keeps_orders_out_and_waits_for_the_one_that_runs() {
    let (_folder, hub, orders) = server("keeping-model");
    orders.0.lock().unwrap().push("Build".into());
    let refused = answer(&hub, set_model(Some("hush"))).unwrap_err();
    assert!(format!("{refused:?}").contains("Build"), "{refused:?}");
    answer(&hub, set_model(None)).expect("one without a key lies open to nobody");
    orders.0.lock().unwrap().clear();
    answer(&hub, set_model(Some("hush"))).expect("kept");
    assert!(keeps_out(&hub));
    let gone = Call::RemoveModel { id: "local".into() };
    answer(&hub, gone).expect("removed");
    assert!(!keeps_out(&hub));
}

#[test]
fn an_order_that_starts_right_now_counts_though_the_factory_does_not_name_it_yet() {
    let (_folder, hub, _orders) = server("keeping-start");
    assert!(!keeps_out(&hub));
    let refused = answer(&hub, set_model(Some("hush"))).unwrap_err();
    let unknown = t("Der Server konnte nicht feststellen, ob gerade Aufträge laufen. Versuche es noch einmal.");
    assert!(format!("{refused:?}").contains(unknown), "{refused:?}");
}

#[test]
fn no_order_starts_while_a_service_is_being_connected_and_one_does_after_it_failed() {
    let (folder, hub, _orders) = server("keeping-connect");
    let (began, goes_on) = (folder.path().join("began"), folder.path().join("goes-on"));
    let text = format!(
        "#!/bin/sh\n: > '{}'\nwhile [ ! -e '{}' ]; do sleep 0.05; done\n",
        began.display(),
        goes_on.display()
    );
    let connect = Call::Connect {
        service: Service::Program(Program {
            command: script(folder.path(), "server", &text).display().to_string(),
            args: Vec::new(),
        }),
        name: "Slow".into(),
        projects: None,
        key: None,
        client: None,
        variables: BTreeMap::from([("WORD".into(), "hush".into())]),
        confirmed: true,
    };
    std::thread::scope(|scope| {
        let connecting = scope.spawn(|| answer(&hub, connect));
        ide_core::testing::eventually(Duration::from_secs(20), "the program runs", || began.exists());
        let kept_out = keeps_out(&hub);
        std::fs::write(&goes_on, "").unwrap();
        assert!(connecting.join().unwrap().is_err(), "it ended without a word");
        assert!(kept_out);
    });
    assert!(!keeps_out(&hub));
}

#[test]
fn what_is_kept_while_an_order_looks_is_seen() {
    let keeping = Keeping::default();
    let looks = std::cell::Cell::new(0);
    let lets_in = keeping.lets_in(&|| {
        looks.set(looks.get() + 1);
        // The first look came too early for the secret that is kept and done right after it.
        drop((looks.get() == 1).then(|| keeping.reserve()));
        looks.get() > 1
    });
    assert!(!lets_in && !keeping.let_in_lately());
    assert_eq!(looks.get(), 2);
}
