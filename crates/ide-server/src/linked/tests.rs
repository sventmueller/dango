mod central;
mod given;
mod real;
mod services;
mod works;

use std::os::unix::net::UnixStream;

use ide_automations::wire::Call as AutomationCall;
use ide_automations::{Automation, Moment, Schedule, Work};
use ide_core::testing::Scratch;
use ide_peering::wire::{Ask, Claim, Condition, Errand, NOT_ALLOWED, Right};
use ide_server_agents::testing::{WAIT, login};
use ide_wire::{Call as Wire, ClientKind, DeviceKind, Listen, NetworkSettings};
use ide_wire_net::dial::{self, open_kept, open_server_kept};

use super::*;
use crate::Client as App;
use crate::net::NetworkCall;
use crate::origin::Peer;

/// A server with the two projects `shop` and `diary`, each with an automation that is planned.
struct Server {
    hub: Arc<Hub>,
    shop: String,
    dir: Scratch,
}

fn plan(hub: &Arc<Hub>, project: &str, name: &str) {
    let automation = Automation {
        id: name.to_lowercase(),
        name: name.to_owned(),
        workspace: project.to_owned(),
        work: Work::Script {
            text: "echo the words of the script".into(),
            again_at_limit: false,
        },
        schedule: Schedule::Day {
            at: Moment::of(3, 0),
            days: Vec::new(),
        },
        on: true,
        most_minutes: None,
    };
    let by = crate::automations::By::Agent;
    crate::automations::answer(hub, AutomationCall::Set { automation }, by).expect("taken");
}

impl Server {
    fn new(name: &str) -> Server {
        let dir = Scratch::new(name);
        let hub = Hub::new("9.9.9", |_| {});
        (hub.agents()).assume_login_environment(login(&dir.path().join("config")));
        hub.keep_tabs(dir.path().join("server-state.json"));
        crate::automations::start(&hub, dir.path().join("server-automations.json"));
        let listed = |folder: &str, planned: &str| {
            let folder = dir.path().join(folder);
            std::fs::create_dir_all(&folder).expect("a folder");
            let project = hub.tabs().list_for_test(&folder, true);
            plan(&hub, &project, planned);
            project
        };
        let shop = listed("shop", "Nightly");
        listed("diary", "Secret");
        hub.network().place(dir.path().join("net"));
        hub.network().start(&hub);
        hub.network().answer(NetworkCall::Set(NetworkSettings {
            listen: Listen::Automatic,
            port: 0,
            local_network: false,
        }));
        stand_in(&hub, &dir.path().join("server-links"));
        Server { hub, shop, dir }
    }

    fn id(&self) -> String {
        own_id(&self.hub).expect("a certificate")
    }

    fn sees_shop(&self) -> Vec<ServerGrant> {
        self.grants(&[Right::State])
    }

    fn grants(&self, rights: &[Right]) -> Vec<ServerGrant> {
        vec![ServerGrant {
            project: self.shop.clone(),
            rights: rights.to_vec(),
        }]
    }

    fn known(&self, other: &Server) -> Option<Known> {
        let id = other.id();
        let list = list(&self.hub).expect("the list");
        list.known.into_iter().find(|known| known.server == id)
    }

    fn sees(&self, other: &Server) -> Option<SharedState> {
        self.known(other)?.state
    }

    fn contact(&self, other: &Server) -> Option<Contact> {
        self.known(other).map(|known| known.contact)
    }

    /// Waits until this server has it that `other` stands as `wanted` says.
    fn hears(&self, other: &Server, what: &str, wanted: impl Fn(&Seen) -> bool) {
        assert!(self.hub.links().wait_for(&other.id(), WAIT, wanted), "{what}");
    }

    fn hears_state(&self, other: &Server) {
        self.hears(other, "it sees the other one", |seen| seen.state.is_some());
    }

    /// The conversations with servers that are open, both ways.
    fn live(&self) -> usize {
        self.hub.network().live_for_test()
    }

    fn allow(&self, other: &Server, allowed: Vec<ServerGrant>) -> Result<Content, Refusal> {
        let server = other.id();
        answer(&self.hub, Call::Allow { server, allowed })
    }

    fn unlink(&self, other: &Server) -> Result<Content, Refusal> {
        answer(&self.hub, Call::Unlink { server: other.id() })
    }

    fn invite(&self) -> Invitation {
        let invitation = answer(&self.hub, Call::Invite {}).expect("an invitation");
        invitation.read().expect("read")
    }

    fn link(&self, own: &Invitation, other: &Invitation, allowed: Vec<ServerGrant>) -> Result<Content, Refusal> {
        let call = Call::Link {
            own: own.public.clone(),
            server: other.clone(),
            allowed,
        };
        answer(&self.hub, call)
    }

    fn join(&self, kind: ClientKind, origin: Origin) -> App {
        let (ours, theirs) = UnixStream::pair().expect("a pair");
        let hub = Arc::clone(&self.hub);
        std::thread::spawn(move || crate::serve::accept(&hub, theirs, origin, crate::serve::seat()));
        App::over(ours, kind, "1").expect("welcome")
    }

    /// Another server's own way in, with the key it really has.
    fn as_other(&self, other: &Server) -> App {
        let id = self.id();
        let name = account(&id);
        let kept = credentials(&other.hub, &name).expect("a store");
        let stream = other.hub.network().reach_server(&id, &kept).expect("a way in");
        App::over(stream, ClientKind::Bridge, "1").expect("welcome")
    }
}

/// What the app does that is signed in at both; `a` may see nothing of `b` where `both` is false.
fn introduce(a: &Server, b: &Server, both: bool) {
    let (from_a, from_b) = (a.invite(), b.invite());
    a.link(&from_a, &from_b, a.sees_shop()).expect("connected");
    let back = if both { b.sees_shop() } else { Vec::new() };
    b.link(&from_b, &from_a, back).expect("connected");
}

fn pair(name: &str) -> (Server, Server) {
    let (a, b) = (Server::new(&format!("{name}-a")), Server::new(&format!("{name}-b")));
    introduce(&a, &b, true);
    a.hears_state(&b);
    b.hears_state(&a);
    (a, b)
}

fn ask(app: &App, ask: &Ask) -> Result<SharedState, String> {
    told(app, ask)
}

/// What `ask` is answered with, or the code it is refused with.
fn told<T: serde::de::DeserializeOwned>(app: &App, ask: &Ask) -> Result<T, String> {
    match app.addon(SERVERS, ask, WAIT) {
        Ok(Some(content)) => Ok(content.read().expect("the answer")),
        Ok(None) => Err("nothing".into()),
        Err(crate::AskError::Refused(why)) => Err(why.code),
        Err(other) => panic!("no answer: {other}"),
    }
}

const LOOK: Ask = Ask::State { claim: None };

#[test]
fn three_servers_see_each_other_without_an_app_and_only_what_was_chosen() {
    let servers = ["linked-one", "linked-two", "linked-three"].map(Server::new);
    let [one, two, three] = &servers;
    introduce(one, two, true);
    introduce(two, three, true);
    introduce(three, one, true);
    for asker in &servers {
        assert!(asker.hub.clients().is_empty(), "no app is there");
        for asked in servers.iter().filter(|asked| asked.id() != asker.id()) {
            asker.hears_state(asked);
            let state = asker.sees(asked).expect("seen");
            assert!(state.at.abs_diff(devices::now()) < 60, "of when it is: {}", state.at);
            let [shop] = state.projects.as_slice() else {
                panic!("the diary was not chosen: {state:?}");
            };
            assert_eq!((shop.title.as_str(), shop.waiting, shop.running), ("shop", 0, 0));
            let [nightly] = shop.entries.as_slice() else {
                panic!("one is planned: {shop:?}");
            };
            assert_eq!(
                (nightly.title.as_str(), nightly.condition),
                ("Nightly", Condition::Planned)
            );
            assert!(nightly.time.is_some());
            let text = serde_json::to_string(&state).expect("json");
            for hidden in [
                "diary",
                "Secret",
                "words of the script",
                &asked.shop,
                &asked.dir.path().display().to_string(),
            ] {
                assert!(!text.contains(hidden), "{hidden} got out: {text}");
            }
            assert_eq!(asker.contact(asked), Some(Contact::Connected));
        }
    }
}

#[test]
fn what_another_server_showed_is_there_after_a_restart_with_its_time() {
    let (a, b) = pair("linked-restart");
    let shown = a.sees(&b).expect("seen");
    note(&a.hub);
    let again = Hub::new("9.9.9", |_| {});
    again.network().place(a.dir.path().join("net"));
    stand_in(&again, &a.dir.path().join("server-links"));
    let kept = again.links().seen().get(&b.id()).cloned().expect("kept");
    assert_eq!(kept.state.map(|state| state.projects), Some(shown.projects));
}

#[test]
fn disconnecting_on_one_side_ends_both_ways_at_once_and_for_good() {
    let (a, b) = pair("linked-unlink");
    let inward = a.as_other(&b);
    assert!(ask(&inward, &LOOK).is_ok());
    assert!(a.live() >= 3, "both ways are open");
    a.unlink(&b).expect("disconnected");
    assert_eq!(a.live(), 0, "nothing is left open once the call is answered");
    assert!(
        inward.addon(SERVERS, &LOOK, WAIT).is_err(),
        "the open conversation ended"
    );
    assert!(a.known(&b).is_none());
    let name = account(&b.id());
    let kept = credentials(&a.hub, &name).expect("a store");
    assert!(dial::Keyring::read(&kept).is_none(), "its key is gone");
    let error = (a.hub.network().reach_server(&b.id(), &kept)).expect_err("it is disconnected");
    assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);

    b.hub.links().wake();
    b.hears(&a, "the other side learns of it", |seen| seen.contact == Contact::Ended);
    let name = account(&a.id());
    let kept = credentials(&b.hub, &name).expect("a store");
    let error = (b.hub.network().reach_server(&a.id(), &kept)).expect_err("it is refused");
    assert_eq!(dial::refusal(&error), Some(dial::Refusal::Unpaired));
    assert!(a.sees(&b).is_none());
}

#[test]
fn a_right_taken_back_holds_for_the_next_ask_of_an_open_conversation() {
    let (a, b) = pair("linked-revoke");
    let inward = a.as_other(&b);
    assert_eq!(ask(&inward, &LOOK).expect("allowed").projects.len(), 1);
    a.allow(&b, Vec::new()).expect("taken back");
    assert_eq!(ask(&inward, &LOOK).expect_err("refused"), NOT_ALLOWED);
    b.hub.links().wake();
    b.hears(&a, "what it showed goes too", |seen| seen.state.is_none());
    assert!(a.sees(&b).is_some(), "the other direction is a right of its own");
}

#[test]
fn a_direction_nobody_allowed_shows_nothing() {
    let (a, b) = (Server::new("linked-oneway-a"), Server::new("linked-oneway-b"));
    introduce(&a, &b, false);
    b.hears_state(&a);
    a.hears(&b, "the other is connected", |seen| seen.contact == Contact::Connected);
    assert_eq!(ask(&b.as_other(&a), &LOOK).expect_err("refused"), NOT_ALLOWED);
    assert!(a.sees(&b).is_none());
}

#[test]
fn as_shipped_work_for_a_mac_and_orders_nobody_is_asked_about_can_be_given_to_nobody() {
    let (a, b) = pair("linked-later");
    let shipped = rights::grantable(cfg!(target_os = "macos"), rights::SHIPS_UNWATCHED_WORK);
    assert_eq!(a.hub.links().grantable(), shipped);
    let mut held = vec![Right::Orders];
    if cfg!(target_os = "macos") {
        held.push(Right::Work);
    }
    for right in held {
        let why = a
            .allow(&b, a.grants(&[Right::State, right]))
            .expect_err("not let out yet");
        assert!(why.is(NOT_YET), "{why:?}");
    }
    let inward = a.as_other(&b);
    let errand = Errand::Order {
        project: a.shop.clone(),
        title: "Tidy".into(),
        text: "Tidy up".into(),
    };
    let asked = Ask::Work {
        claim: None,
        id: "w-1".into(),
        errand,
    };
    assert_eq!(ask(&inward, &asked).expect_err("refused"), NOT_ALLOWED);
    assert!(ask(&inward, &LOOK).is_ok(), "the rest stays usable");
}

#[test]
fn a_claim_adds_nothing_and_a_server_behind_the_asking_one_gets_nothing() {
    let (a, b) = pair("linked-claim");
    let inward = a.as_other(&b);
    let claimed = |by: &str, from: Option<&str>| Ask::State {
        claim: Some(Claim {
            by: by.into(),
            automation: false,
            from: from.map(str::to_owned),
        }),
    };
    let own = ask(&inward, &claimed("the user of this server", None)).expect("allowed");
    assert_eq!(own.projects.len(), 1);
    let third = ask(&inward, &claimed("a thread", Some("a third server")));
    assert_eq!(third.expect_err("refused"), NOT_ALLOWED);
}

#[test]
fn another_server_is_no_client_and_hears_no_event() {
    let (a, b) = pair("linked-events");
    let inward = a.as_other(&b);
    let (tell, heard) = std::sync::mpsc::channel();
    inward.on_event(move |event| {
        if event.is_some() {
            let _ = tell.send(());
        }
    });
    let app = a.join(ClientKind::Mac, Origin::Local);
    assert_eq!(a.hub.clients().len(), 1, "the app alone");
    a.hub.connected().tell(SERVERS, &Call::List {});
    a.hub.tabs().list_for_test(&a.dir.path().join("more"), true);
    a.hub.connected().broadcast(&ide_wire::Event::Addon {
        addon: ide_wire::capability::CENTRAL.into(),
        event: Content::of(&"news").expect("json"),
    });
    assert!(ask(&inward, &LOOK).is_ok(), "an answer after the events");
    assert!(heard.try_recv().is_err(), "nothing came before it");
    drop(app);
}

#[test]
fn only_the_users_own_app_may_connect_servers() {
    let server = Server::new("linked-manage");
    let device = |kind| {
        Origin::Device(Peer {
            id: "d".into(),
            name: "n".into(),
            kind,
        })
    };
    for (kind, origin) in [
        (ClientKind::Phone, device(DeviceKind::Phone)),
        (ClientKind::Mac, device(DeviceKind::Phone)),
    ] {
        let client = server.join(kind.clone(), origin);
        for call in [Call::List {}, Call::Invite {}, Call::Unlink { server: "x".into() }] {
            assert!(client.addon(SERVERS, &call, WAIT).is_err(), "{kind:?} {call:?}");
        }
    }
    let (a, b) = pair("linked-manage-pair");
    let inward = a.as_other(&b);
    for call in [
        Call::List {},
        Call::Invite {},
        Call::Allow {
            server: b.id(),
            allowed: a.sees_shop(),
        },
    ] {
        assert!(
            inward.addon(SERVERS, &call, WAIT).is_err(),
            "it gives itself nothing: {call:?}"
        );
    }
    assert!(inward.ask(Wire::PairingCode, WAIT).is_err());
}

#[test]
fn the_key_of_a_server_opens_no_door_of_devices_and_that_of_a_device_none_of_servers() {
    let (a, b) = pair("linked-doors");
    let address = a.hub.network().await_server().remove(0);
    let (_, fingerprint) = a.hub.network().tls().expect("a certificate");
    let name = account(&a.id());
    let kept = credentials(&b.hub, &name).expect("a store");
    let error = open_kept(&address, &kept, devices::now(), WAIT).expect_err("no device");
    assert_eq!(dial::refusal(&error), Some(dial::Refusal::Unpaired));

    let pair = KeyPair::new().expect("a key");
    let call = NetworkCall::Enroll {
        name: "Mac".into(),
        public: pair.public().to_text(),
        kind: DeviceKind::Mac,
        replaces: Vec::new(),
        allowed: None,
    };
    a.hub.network().answer(call);
    let store = ide_secrets::Memory::default();
    keep(
        &store,
        "device",
        &Credentials::of_pair(pair, devices::now(), fingerprint),
    )
    .expect("kept");
    let device = Kept::new(&store, "device");
    assert!(open_kept(&address, &device, devices::now(), WAIT).is_ok());
    let error = open_server_kept(&address, &device, devices::now(), WAIT).expect_err("no server");
    assert_eq!(dial::refusal(&error), Some(dial::Refusal::Unpaired));
}

#[test]
fn a_key_that_is_due_is_renewed_on_the_way_in() {
    let (a, b) = pair("linked-renewed");
    let id = a.id();
    let name = account(&id);
    let public = |hub: &Hub| {
        let kept = dial::Keyring::read(&credentials(hub, &name).expect("a store")).expect("a key");
        match kept.key {
            Secret::Pair(pair) => pair.public().to_text(),
            _ => panic!("a server has a pair"),
        }
    };
    let before = public(&b.hub);
    let later = devices::now() + 91 * 24 * 60 * 60;
    let address = a.hub.network().await_server().remove(0);
    let kept = credentials(&b.hub, &name).expect("a store");
    drop(open_server_kept(&address, &kept, later, WAIT).expect("in by the old key"));
    drop(open_server_kept(&address, &kept, later, WAIT).expect("in by the new one"));
    let after = public(&b.hub);
    assert_ne!(before, after);
    let holder = |key: &str| {
        let key = ide_wire_net::PublicKey::from_text(key).expect("a key");
        a.hub.network().directory().holder(key)
    };
    assert_eq!(holder(&before), None, "the old one is worth nothing");
    assert_eq!(holder(&after), Some(b.id()));
}

#[test]
fn an_invitation_works_once_and_only_for_the_server_that_gave_it() {
    let (a, b) = (Server::new("linked-once-a"), Server::new("linked-once-b"));
    let (from_a, from_b) = (a.invite(), b.invite());
    let why = b.link(&from_a, &from_b, Vec::new()).expect_err("not its own");
    assert!(!why.reason.is_empty());
    assert!(a.link(&from_a, &from_a, Vec::new()).is_err(), "not with itself");
    a.link(&from_a, &from_b, Vec::new()).expect("connected");
    a.link(&from_a, &from_b, Vec::new())
        .expect("the answer may have been lost");
    a.unlink(&b).expect("disconnected");
    let why = a.link(&from_a, &from_b, Vec::new()).expect_err("spent");
    assert!(why.is(refusal::GONE), "{why:?}");
    let unknown = vec![ServerGrant {
        project: "no project".into(),
        rights: vec![Right::State],
    }];
    let why = a.link(&a.invite(), &from_b, unknown).expect_err("no such project");
    assert!(why.is(refusal::GONE), "{why:?}");
}

/// A doorman that knows devices, whatever else lies in its folder: as a server of the version before had it, or one to
/// which the other server comes from `outside` the tailnet.
struct Older {
    hub: Arc<Hub>,
    outside: bool,
}

impl ide_wire_net::admit::ServerDoor for Older {
    fn takes(&self, _: std::net::IpAddr) -> bool {
        false
    }

    fn holder(&self, public: ide_wire_net::PublicKey) -> Option<String> {
        self.hub.network().directory().holder(public)
    }

    fn enrolled(&self, _: &str, _: ide_wire_net::PublicKey) {}

    fn admitted(&self, _: &str, _: ide_wire_net::PublicKey) {}
}

impl ide_wire_net::admit::Doorman for Older {
    fn holder(&self, public: ide_wire_net::PublicKey) -> Option<String> {
        ide_wire_net::admit::Doorman::holder(self.hub.network(), public)
    }

    fn keys(&self, _: &str) -> Option<ide_wire_net::DeviceKeys> {
        None
    }

    fn attempt(&self) -> Option<String> {
        None
    }

    fn registered(&self, _: &str, _: ide_wire_net::PublicKey) -> std::io::Result<String> {
        Err(std::io::Error::other("no code is open"))
    }

    fn enrolled(&self, _: &str, _: ide_wire_net::DeviceKey, _: ide_wire_net::PublicKey) -> std::io::Result<()> {
        Err(std::io::Error::other("no device"))
    }

    fn admitted(&self, _: &str, _: ide_wire_net::DeviceKey) {}

    fn servers(&self) -> Option<&dyn ide_wire_net::admit::ServerDoor> {
        if self.outside { Some(self) } else { None }
    }
}

/// Why `b`, which `a` has in its directory, does not get in where `a` has such a doorman.
fn turned_away(a: &Server, b: &Server, outside: bool) -> std::io::Error {
    assert!(a.known(b).is_some(), "the entry is there");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("an address").to_string();
    let hub = Arc::clone(&a.hub);
    let opened = std::thread::spawn(move || {
        let (stream, _) = listener.accept().expect("a connection");
        let doorman = Older {
            hub: Arc::clone(&hub),
            outside,
        };
        hub.network().open_by(&hub, (stream, crate::serve::seat()), &doorman);
    });
    let name = account(&a.id());
    let kept = credentials(&b.hub, &name).expect("a store");
    let error = open_server_kept(&address, &kept, devices::now(), WAIT).expect_err("refused");
    opened.join().expect("answered");
    error
}

#[test]
fn a_server_of_the_version_before_refuses_although_the_entry_is_there() {
    let (a, b) = pair("linked-older");
    let error = turned_away(&a, &b, false);
    assert_eq!(dial::refusal(&error), Some(dial::Refusal::TooOld));
}

#[test]
fn a_server_from_outside_the_tailnet_is_refused_with_the_right_key() {
    let (a, b) = pair("linked-outside");
    let error = turned_away(&a, &b, true);
    assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
    assert!(error.to_string().contains("tailnet"), "{error}");
}

#[test]
fn on_a_mac_only_the_signed_app_may_connect_servers_and_on_linux_the_user_at_the_socket() {
    assert!(is_the_app(&Origin::Local, true, true));
    assert!(!is_the_app(&Origin::Local, false, true));
    assert!(is_the_app(&Origin::Local, false, false));
    let phone = Origin::Device(Peer {
        id: "d".into(),
        name: "n".into(),
        kind: DeviceKind::Phone,
    });
    for on_a_mac in [true, false] {
        assert!(!is_the_app(&phone, false, on_a_mac));
    }
}
