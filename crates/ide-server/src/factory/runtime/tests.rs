use std::sync::Mutex;

use ide_leitstand::WindowsHost;

use super::*;

/// Keeps the notices the server posts itself.
#[derive(Default)]
struct Kept(Mutex<Vec<Notice>>);

impl Notifier for Kept {
    fn post(&self, notice: &Notice) {
        self.0.lock().unwrap().push(notice.clone());
    }
}

fn factory(notifier: Arc<Kept>, attached: &[&str]) -> ServerFactory {
    factory_of(Hub::new("9.9.9", |_| {}), notifier, attached)
}

fn factory_of(hub: Arc<Hub>, notifier: Arc<Kept>, attached: &[&str]) -> ServerFactory {
    ServerFactory {
        leitstand: Leitstand::default(),
        served: Served::default(),
        hub,
        notifier,
        attached: RefCell::new(attached.iter().map(PathBuf::from).collect()),
        sleep: None,
    }
}

/// A served hub with a Mac client whose factory events arrive on the receiver.
struct WithMac {
    hub: Arc<Hub>,
    heard: std::sync::mpsc::Receiver<Event>,
    /// The sessions the client heard to have something new.
    fed: std::sync::mpsc::Receiver<u64>,
    _client: crate::Client,
    _dir: ide_core::testing::Scratch,
}

fn with_mac(name: &str) -> WithMac {
    let dir = ide_core::testing::Scratch::new(name);
    let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = Hub::new("9.9.9", |_| {});
    crate::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
    let client = crate::Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap();
    let (tell, heard) = std::sync::mpsc::channel();
    let (tell_fed, fed) = std::sync::mpsc::channel();
    client.on_event(move |event| match event {
        Some(ide_wire::Event::Addon { event, .. }) => {
            if let Ok(event) = event.read::<Event>() {
                let _ = tell.send(event);
            }
        }
        Some(ide_wire::Event::SessionFed { id }) => {
            let _ = tell_fed.send(id);
        }
        _ => {}
    });
    WithMac {
        hub,
        heard,
        fed,
        _client: client,
        _dir: dir,
    }
}

impl WithMac {
    fn next(&self) -> Event {
        self.heard
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap_or_else(|_| panic!("the client hears the factory's event"))
    }
}

#[test]
fn a_folder_a_client_attached_stays_shown_after_the_client_left() {
    let factory = factory(Arc::default(), &["/w"]);
    factory.served.client_left(&factory.leitstand, 1);
    assert!(
        factory.shows(Path::new("/w")),
        "its orders do not pause without a window"
    );
    assert!(!factory.shows(Path::new("/other")));
}

#[test]
fn without_a_mac_client_the_server_posts_an_orders_notice_itself() {
    let kept = Arc::new(Kept::default());
    let factory = factory(Arc::clone(&kept), &["/w"]);
    factory.notify(Path::new("/w"), &OrderId("o-1".into()), "CSV".into(), "wartet");
    let posted = kept.0.lock().unwrap();
    assert_eq!(posted.len(), 1);
    assert_eq!(
        (posted[0].key.as_str(), posted[0].body.as_str()),
        ("order-o-1", "wartet")
    );
}

#[test]
fn the_iphone_hears_nothing_about_orders_of_a_folder_whose_factory_does_not_run() {
    let factory = factory(Arc::default(), &["/w"]);
    let call = crate::factory::OrderCall::Sessions { workspace: "w".into() };
    assert_eq!(companion::orders(&factory, Path::new("/w"), call), None);
}

#[test]
fn a_factory_without_orders_has_nothing_running_to_stop() {
    assert!(factory(Arc::default(), &[]).running().is_empty());
}

#[test]
fn the_clients_hear_what_the_views_show_anew() {
    use ide_leitstand::ViewsHost;
    let mac = with_mac("sf-views");
    let factory = factory_of(Arc::clone(&mac.hub), Arc::default(), &["/w"]);
    factory.refresh_activity(Path::new("/w"));
    assert_eq!(mac.next(), Event::Activity(PathBuf::from("/w")));
    factory.session_fed(SessionId::new(5));
    assert_eq!(
        mac.fed.recv_timeout(std::time::Duration::from_secs(10)),
        Ok(5),
        "as of every other session"
    );
    factory.draft_started(Path::new("/w"), "d-1", Err(vec!["no goal".into()]));
    assert_eq!(
        mac.next(),
        Event::DraftStarted {
            root: PathBuf::from("/w"),
            draft: "d-1".into(),
            outcome: Err(vec!["no goal".into()]),
        }
    );
}

#[test]
fn with_a_mac_client_the_mac_posts_an_orders_notice_and_the_server_does_not() {
    let mac = with_mac("sf-notify");
    let kept = Arc::new(Kept::default());
    let factory = factory_of(Arc::clone(&mac.hub), Arc::clone(&kept), &["/w"]);
    assert!(mac.hub.has_mac_client());
    factory.notify(Path::new("/w"), &OrderId("o-1".into()), "CSV".into(), "wartet");
    assert_eq!(
        mac.next(),
        Event::Notify {
            root: PathBuf::from("/w"),
            order: OrderId("o-1".into()),
            title: "CSV".into(),
            body: "wartet".into(),
        }
    );
    assert!(kept.0.lock().unwrap().is_empty());
}

#[test]
fn every_order_call_of_a_folder_without_the_factory_is_left_unanswered() {
    use crate::factory::OrderCall;
    let factory = factory(Arc::default(), &["/w"]);
    let calls = [
        OrderCall::View {
            workspace: "w".into(),
            session: "w-order-o-1".into(),
        },
        OrderCall::Diff {
            workspace: "w".into(),
            session: "w-order-o-1".into(),
            file: "a.rs".into(),
        },
        OrderCall::Act {
            workspace: "w".into(),
            session: "w-order-o-1".into(),
            act: ide_companion::OrderAct::Approve,
        },
        OrderCall::New("CSV".into()),
    ];
    for call in calls {
        assert_eq!(companion::orders(&factory, Path::new("/w"), call), None);
    }
}
