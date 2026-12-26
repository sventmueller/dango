use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread::JoinHandle;

use ide_companion::Report;
use ide_wire::{ClientKind, NewWorkspace};
use ide_wire_net::dial::{self, Keyring};
use ide_wire_net::{KeyPair, Secret};

use std::io;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_core::LockIgnoringPoison;
use ide_wire::{Call, DeviceKind, Reply, refusal};
use ide_wire_net::admit::{Admission, Doorman, Limits};
use ide_wire_net::{Credentials, DeviceKey, DeviceKeys, Fingerprint, PublicKey};

use crate::Client;
use crate::hub::Hub;
use crate::net::{NetworkCall, devices, slots};
use crate::tabs::workspace_list::Remembered;

const WAIT: Duration = Duration::from_secs(5);

/// A hub that keeps its devices in `dir`, as a server started there does; nothing listens.
fn hub(dir: &Path) -> Arc<Hub> {
    let hub = Hub::new("9.9.9", |_| {});
    hub.network().place(dir.join("net"));
    hub.tabs().use_trust(Arc::new(Remembered::default()));
    hub
}

/// Opens the next connection to the address with `doorman` at the door of `hub`; the thread ends once the hub has it.
fn door(hub: &Arc<Hub>, doorman: impl Doorman + 'static) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let hub = Arc::clone(hub);
    let opened = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        hub.network().open_by(&hub, (stream, crate::serve::seat()), &doorman);
    });
    (address, opened)
}

/// Runs `admit` alone on the next connection to the address, on `config` and within `limits`.
fn admission(
    hub: &Arc<Hub>,
    config: Arc<ide_wire_net::rustls::ServerConfig>,
    limits: Limits,
) -> (String, JoinHandle<io::Result<Admission>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let hub = Arc::clone(hub);
    let opened = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let (_, fingerprint) = hub.network().tls().unwrap();
        ide_wire_net::admit::admit(stream, config, fingerprint, hub.network(), limits)
    });
    (address, opened)
}

fn limits() -> Limits {
    Limits {
        until: Instant::now() + WAIT,
        only_pairing: false,
    }
}

/// What a doorman does around the network's own answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dies {
    Never,
    BeforeKeeping,
    AfterKeeping,
    BeforeMoving,
    AfterMoving,
}

/// The network's own doorman, with a server that dies at one step, or waits before it lets a device in.
struct Door {
    hub: Arc<Hub>,
    dies: Dies,
    waits: Option<(mpsc::Sender<()>, Mutex<mpsc::Receiver<()>>)>,
}

impl Door {
    fn open(hub: &Arc<Hub>) -> Door {
        Door::that_dies(hub, Dies::Never)
    }

    fn that_dies(hub: &Arc<Hub>, dies: Dies) -> Door {
        Door {
            hub: Arc::clone(hub),
            dies,
            waits: None,
        }
    }

    /// Ends the opening's thread as a crash would, without an answer to the device and without a report.
    fn die_at(&self, step: Dies) {
        if self.dies == step {
            std::panic::resume_unwind(Box::new("the server died"));
        }
    }
}

impl Doorman for Door {
    fn holder(&self, public: PublicKey) -> Option<String> {
        self.hub.network().holder(public)
    }

    fn keys(&self, device: &str) -> Option<DeviceKeys> {
        self.hub.network().keys(device)
    }

    fn attempt(&self) -> Option<String> {
        self.hub.network().attempt()
    }

    fn registered(&self, name: &str, public: PublicKey) -> io::Result<String> {
        self.hub.network().registered(name, public)
    }

    fn enrolled(&self, device: &str, current: DeviceKey, next: PublicKey) -> io::Result<()> {
        self.die_at(Dies::BeforeKeeping);
        self.hub.network().enrolled(device, current, next)?;
        self.die_at(Dies::AfterKeeping);
        Ok(())
    }

    fn admitted(&self, device: &str, key: DeviceKey) {
        self.die_at(Dies::BeforeMoving);
        self.hub.network().admitted(device, key);
        self.die_at(Dies::AfterMoving);
        if let Some((reached, go)) = &self.waits {
            reached.send(()).unwrap();
            go.lock_ignoring_poison().recv().unwrap();
        }
    }
}

/// A device's keychain that fails, as when the app died, at the changes numbered `fails`.
struct Keychain {
    kept: Mutex<(Option<Credentials>, u32)>,
    fails: Vec<u32>,
}

impl Keychain {
    fn of(credentials: Credentials, fails: &[u32]) -> Keychain {
        Keychain {
            kept: Mutex::new((Some(credentials), 0)),
            fails: fails.to_vec(),
        }
    }

    fn now(&self) -> Credentials {
        self.read().unwrap()
    }
}

impl Keyring for Keychain {
    fn read(&self) -> Option<Credentials> {
        self.kept.lock_ignoring_poison().0.clone()
    }

    fn replace(&self, before: &Credentials, after: &Credentials) -> io::Result<bool> {
        let mut kept = self.kept.lock_ignoring_poison();
        kept.1 += 1;
        if self.fails.contains(&kept.1) {
            return Err(io::Error::other("the app died"));
        }
        if kept.0.as_ref() != Some(before) {
            return Ok(false);
        }
        kept.0 = Some(after.clone());
        Ok(true)
    }
}

/// A device with a key the server made, as one from before key pairs holds it.
fn shared_device(hub: &Arc<Hub>) -> Credentials {
    let (device, key) = hub.network().book().add("iPhone").unwrap();
    let (_, fingerprint) = hub.network().tls().unwrap();
    Credentials::shared(device, key, fingerprint)
}

fn pair_device(hub: &Arc<Hub>, kind: DeviceKind, made: u64) -> Credentials {
    let pair = KeyPair::new().unwrap();
    let call = NetworkCall::Enroll {
        name: "device".into(),
        public: pair.public().to_text(),
        kind,
        replaces: Vec::new(),
        allowed: None,
    };
    let Reply::Enrolled(enrolled) = hub.network().answer(call) else {
        panic!("not enrolled");
    };
    let credentials = Credentials::of_pair(pair, made, Fingerprint::from_hex(&enrolled.fingerprint).unwrap());
    assert_eq!(credentials.device, enrolled.device);
    credentials
}

fn revoke(hub: &Arc<Hub>, id: &str) -> Reply {
    hub.network().answer(NetworkCall::Revoke { id: id.to_owned() })
}

#[test]
fn an_iphone_revoked_before_its_enrollment_arrives_stays_out_until_a_later_word() {
    let dir = ide_core::testing::Scratch::new("net-enroll-late");
    let hub = hub(dir.path());
    let public = KeyPair::new().unwrap().public();
    let enroll = |allowed| {
        hub.network().answer(NetworkCall::Enroll {
            name: "iPhone".into(),
            public: public.to_text(),
            kind: DeviceKind::Phone,
            replaces: Vec::new(),
            allowed,
        })
    };
    let word = |at_ms| {
        Some(ide_wire::Allowance {
            at_ms,
            devices: Vec::new(),
        })
    };
    let first = devices::now() * 1000;
    assert!(matches!(enroll(word(first)), Reply::Enrolled(_)));
    assert_eq!(revoke(&hub, &public.device_id()), Reply::Done);
    for late in [enroll(word(first)), enroll(None)] {
        assert!(late.is_refused_as(refusal::REVOKED), "{late:?}");
    }
    assert_eq!(hub.network().state().revoked.len(), 1, "it stays revoked");
    assert!(matches!(enroll(word(first + 60_000)), Reply::Enrolled(_)));
    assert!(hub.network().state().revoked.is_empty());
}

#[test]
fn a_revoked_device_loses_its_terminals_and_no_other() {
    let dir = ide_core::testing::Scratch::new("net-revoked-terminals");
    let hub = hub(dir.path());
    let off = ide_wire::NetworkSettings {
        listen: ide_wire::Listen::Off,
        port: 0,
        local_network: false,
    };
    assert!(matches!(hub.network().answer(NetworkCall::Set(off)), Reply::Network(_)));
    hub.network().start(&hub);
    let device = pair_device(&hub, DeviceKind::Phone, devices::now()).device;
    let open = |device: Option<String>| {
        let spec = ide_wire::TerminalSpec {
            program: ide_wire::TerminalProgram::Command {
                program: "/bin/cat".into(),
                args: Vec::new(),
            },
            cwd: dir.path().to_path_buf(),
            columns: 20,
            rows: 4,
            env: vec![("PATH".into(), "/usr/bin:/bin".into())],
            shell_integration: false,
            ssh_integration: false,
            scrollback: 100,
            name: None,
        };
        let by = ide_thread::actor::Actor {
            device,
            ..ide_thread::actor::Actor::of(ide_thread::actor::PHONE)
        };
        hub.terminals().open(spec, &by).unwrap().id
    };
    let (its, another, local) = (open(Some(device.clone())), open(Some("d-2".into())), open(None));
    assert_eq!(revoke(&hub, &device), Reply::Done);
    assert!(!hub.terminals().holds(its));
    for id in [another, local] {
        assert!(hub.terminals().close(id));
    }
}

#[test]
fn a_device_revoked_while_it_is_let_in_never_reaches_the_hub() {
    let dir = ide_core::testing::Scratch::new("net-revoked-before");
    let hub = hub(dir.path());
    let credentials = pair_device(&hub, DeviceKind::Phone, devices::now());
    let (reached, at_the_door) = mpsc::channel();
    let (go, waits) = mpsc::channel();
    let doorman = Door {
        waits: Some((reached, Mutex::new(waits))),
        ..Door::open(&hub)
    };
    let (address, opened) = door(&hub, doorman);
    let device = credentials.device.clone();
    let dialed = std::thread::spawn(move || dial::open(&address, &credentials, WAIT));
    at_the_door.recv_timeout(WAIT).unwrap();
    assert!(matches!(revoke(&hub, &device), Reply::Done));
    go.send(()).unwrap();
    opened.join().unwrap();
    let mut stream = dialed.join().unwrap().unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    assert_eq!(io::Read::read(&mut stream, &mut [0]).unwrap(), 0, "it ended");
    assert!(hub.connected().get(1).is_none(), "the hub never saw it");
}

#[test]
fn a_device_revoked_once_it_was_let_in_loses_its_connection() {
    let dir = ide_core::testing::Scratch::new("net-revoked-after");
    let hub = hub(dir.path());
    let credentials = pair_device(&hub, DeviceKind::Phone, devices::now());
    let (address, opened) = door(&hub, Door::open(&hub));
    let client = Client::remote(&address, &credentials, ClientKind::Phone, "1").unwrap();
    opened.join().unwrap();
    assert!(client.is_open());
    assert!(matches!(revoke(&hub, &credentials.device), Reply::Done));
    assert!(client.call(Call::Ping, WAIT).is_err());
    assert!(
        matches!(revoke(&hub, &credentials.device), Reply::Refused(_)),
        "nothing is left of it"
    );
}

#[test]
fn revoking_a_device_the_book_lost_still_ends_what_is_connected() {
    let dir = ide_core::testing::Scratch::new("net-revoked-twice");
    let hub = hub(dir.path());
    let (mut ours, theirs) = UnixStream::pair().unwrap();
    hub.network().track("gone", &theirs).unwrap();
    assert!(matches!(revoke(&hub, "gone"), Reply::Done));
    ours.set_read_timeout(Some(WAIT)).unwrap();
    assert_eq!(io::Read::read(&mut ours, &mut [0]).unwrap(), 0);
    assert!(matches!(revoke(&hub, "gone"), Reply::Refused(_)));
}

/// What the server does while a device moves to a new key pair, and which changes of its keychain the app does not live
/// to make.
type Interrupted = (Dies, &'static [u32]);

/// Every step at which a device with a shared key can be interrupted, whose move takes one connection.
const SHARED: [Interrupted; 6] = [
    (Dies::BeforeKeeping, &[]),
    (Dies::AfterKeeping, &[]),
    (Dies::BeforeMoving, &[]),
    (Dies::AfterMoving, &[]),
    (Dies::Never, &[1]),
    (Dies::Never, &[2]),
];
/// The same for the connection in which an old key pair names its successor.
const NAMING: [Interrupted; 4] = [
    (Dies::BeforeKeeping, &[]),
    (Dies::AfterKeeping, &[]),
    (Dies::AfterMoving, &[]),
    (Dies::Never, &[1]),
];
/// The same for the connection after that, which shows the successor.
const SHOWING: [Interrupted; 3] = [(Dies::BeforeMoving, &[]), (Dies::AfterMoving, &[]), (Dies::Never, &[2])];

/// Moves the device `start` gives to a new key pair, interrupted as `step` says after `before` connections that were
/// not, then goes on with a server started anew.
fn interrupted(start: fn(&Arc<Hub>) -> Credentials, before: usize, step: Interrupted) {
    let (dies, fails) = step;
    let dir = ide_core::testing::Scratch::new("net-interrupted");
    let first = hub(dir.path());
    let old = start(&first);
    let keychain = Keychain::of(old.clone(), fails);
    let open = |address: &str| dial::open_kept(address, &keychain, devices::now(), WAIT).map(drop);
    for _ in 0..before {
        open(&Doors::of(&first).address).unwrap();
    }
    let (address, opened) = door(&first, Door::that_dies(&first, dies));
    assert_eq!(open(&address).is_err(), dies != Dies::Never, "{before} {step:?}");
    let _ = opened.join();
    drop(first);

    let again = hub(dir.path());
    let doors = Doors::of(&again);
    for _ in 0..2 {
        open(&doors.address).unwrap_or_else(|error| panic!("locked out after {before} {step:?}: {error}"));
    }
    let after = keychain.now();
    let Secret::Pair(pair) = &after.key else {
        panic!("no pair after {before} {step:?}")
    };
    assert!(after.key != old.key && after.next.is_none(), "{before} {step:?}");
    assert_eq!(after.device, old.device);
    let keys = again.network().keys(&after.device).unwrap();
    assert!(keys.current == DeviceKey::Public(pair.public()) && keys.next.is_none());
    let refused = dial::open(&doors.address, &old, WAIT).unwrap_err();
    assert!(
        dial::is_unpaired(&refused),
        "the old key is worth nothing now: {refused}"
    );
}

#[test]
fn a_shared_key_gives_way_to_a_pair_whatever_dies_on_the_way() {
    for step in SHARED {
        interrupted(shared_device, 0, step);
    }
}

#[test]
fn an_old_key_pair_gives_way_to_a_new_one_whatever_dies_on_the_way() {
    let old_pair: fn(&Arc<Hub>) -> Credentials = |hub| pair_device(hub, DeviceKind::Phone, 0);
    for step in NAMING {
        interrupted(old_pair, 0, step);
    }
    for step in SHOWING {
        interrupted(old_pair, 1, step);
    }
}

/// Opens every connection to the address as the network itself does, one after the other, until this is dropped.
struct Doors {
    address: String,
    closed: Arc<AtomicBool>,
    opening: Option<JoinHandle<()>>,
}

impl Doors {
    fn of(hub: &Arc<Hub>) -> Doors {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let (hub, closed) = (Arc::clone(hub), Arc::new(AtomicBool::new(false)));
        let until = Arc::clone(&closed);
        let opening = std::thread::spawn(move || {
            for stream in listener.incoming() {
                if until.load(Ordering::Acquire) {
                    return;
                }
                hub.network().open(&hub, stream.unwrap(), crate::serve::seat());
            }
        });
        Doors {
            address,
            closed,
            opening: Some(opening),
        }
    }
}

impl Drop for Doors {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        let _ = TcpStream::connect(&self.address);
        let _ = self.opening.take().map(JoinHandle::join);
    }
}

#[test]
fn two_connections_that_move_a_device_at_once_both_get_in() {
    let dir = ide_core::testing::Scratch::new("net-at-once");
    let hub = hub(dir.path());
    let keychain = Keychain::of(shared_device(&hub), &[]);
    // The second one read the old key before the first kept its new one, and comes to the door after it moved.
    struct Late<'a>(&'a Keychain, Mutex<Option<Credentials>>);
    impl Keyring for Late<'_> {
        fn read(&self) -> Option<Credentials> {
            self.1.lock_ignoring_poison().take().or_else(|| self.0.read())
        }

        fn replace(&self, before: &Credentials, after: &Credentials) -> io::Result<bool> {
            self.0.replace(before, after)
        }
    }
    let late = Late(&keychain, Mutex::new(keychain.read()));
    let doors = Doors::of(&hub);
    dial::open_kept(&doors.address, &keychain, devices::now(), WAIT).unwrap();
    let moved = keychain.now();
    dial::open_kept(&doors.address, &late, devices::now(), WAIT).unwrap();
    assert!(keychain.now() == moved, "one key pair for both");
}

#[test]
fn a_fresh_key_pair_stays_until_it_is_old() {
    let dir = ide_core::testing::Scratch::new("net-renewal");
    let hub = hub(dir.path());
    let made = devices::now();
    let keychain = Keychain::of(pair_device(&hub, DeviceKind::Phone, made), &[]);
    let before = keychain.now();
    let renewal = ide_wire_net::keys::RENEWAL.as_secs();
    let doors = Doors::of(&hub);
    let open = |now| drop(dial::open_kept(&doors.address, &keychain, now, WAIT).unwrap());
    open(made + renewal);
    assert!(keychain.now() == before);
    open(made + renewal + 1);
    assert!(keychain.now().key == before.key, "until the new one was shown");
    open(made + renewal + 2);
    let after = keychain.now();
    assert!(after.key != before.key && after.next.is_none());
    assert_eq!(after.made, made + renewal + 1);
}

#[test]
fn a_key_of_another_device_takes_no_devices_place() {
    let dir = ide_core::testing::Scratch::new("net-taken-key");
    let hub = hub(dir.path());
    let mine = shared_device(&hub);
    let other = pair_device(&hub, DeviceKind::Mac, devices::now());
    let Secret::Pair(pair) = &other.key else {
        panic!("no pair")
    };
    let mut moving = serde_json::to_value(&mine).unwrap();
    moving["next"] = serde_json::json!({"key": pair, "made": 1});
    let keychain = Keychain::of(serde_json::from_value(moving).unwrap(), &[]);
    let doors = Doors::of(&hub);
    dial::open_kept(&doors.address, &keychain, devices::now(), WAIT).unwrap();
    assert!(
        keychain.now().key == mine.key,
        "it came in by its own key and keeps that"
    );
    assert_eq!(hub.network().holder(pair.public()), Some(other.device));
}

#[test]
fn a_server_from_before_key_pairs_gets_no_opening_it_cannot_read() {
    let dir = ide_core::testing::Scratch::new("net-old-server");
    let hub = hub(dir.path());
    let (config, _) = hub.network().tls().unwrap();
    let old = ide_wire_net::rustls::ServerConfig::builder_with_provider(Arc::clone(config.crypto_provider()))
        .with_protocol_versions(&[&ide_wire_net::rustls::version::TLS13])
        .unwrap()
        .with_no_client_auth()
        .with_cert_resolver(Arc::clone(&config.cert_resolver));
    let old = Arc::new(old);

    let keychain = Keychain::of(shared_device(&hub), &[]);
    let before = keychain.now().key;
    let (address, opened) = admission(&hub, Arc::clone(&old), limits());
    dial::open_kept(&address, &keychain, devices::now(), WAIT).unwrap();
    assert!(matches!(opened.join().unwrap(), Ok(Admission::Device { id, .. }) if id == keychain.now().device));
    assert!(keychain.now().key == before, "it keeps its key");

    let pair = pair_device(&hub, DeviceKind::Phone, devices::now());
    let (address, opened) = admission(&hub, Arc::clone(&old), limits());
    let error = dial::open(&address, &pair, WAIT).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
    assert!(!matches!(opened.join().unwrap(), Ok(Admission::Device { .. })));

    let code = hub.network().book().open_pairing().unwrap().code;
    let (address, opened) = admission(&hub, old, limits());
    let error = dial::pair(&address, &code, "iPhone", WAIT).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
    assert!(!matches!(opened.join().unwrap(), Ok(Admission::Paired { .. })));
}

#[test]
fn an_opening_whose_time_is_up_ends_and_frees_its_place() {
    let dir = ide_core::testing::Scratch::new("net-late");
    let hub = hub(dir.path());
    let (config, _) = hub.network().tls().unwrap();
    let late = Limits {
        until: Instant::now(),
        only_pairing: false,
    };
    let (address, opened) = admission(&hub, config, late);
    let _peer = TcpStream::connect(address).unwrap();
    assert_eq!(opened.join().unwrap().unwrap_err().kind(), io::ErrorKind::TimedOut);
}

#[test]
fn a_device_that_pairs_without_an_open_code_hears_that_there_is_none() {
    let dir = ide_core::testing::Scratch::new("net-no-code");
    let hub = hub(dir.path());
    let (config, _) = hub.network().tls().unwrap();
    let (address, opened) = admission(&hub, config, limits());
    let refused = dial::pair(&address, "123456", "iPhone", WAIT).unwrap_err();
    assert_eq!(dial::refusal(&refused), Some(dial::Refusal::NoCode));
    assert!(matches!(opened.join().unwrap(), Ok(Admission::Refused(_))));
}

#[test]
fn the_place_kept_for_pairing_admits_no_paired_device_but_pairs_a_new_one() {
    let dir = ide_core::testing::Scratch::new("net-pairing-place");
    let hub = hub(dir.path());
    let (config, _) = hub.network().tls().unwrap();
    let only_pairing = || Limits {
        only_pairing: true,
        ..limits()
    };
    let paired = pair_device(&hub, DeviceKind::Phone, devices::now());
    let (address, opened) = admission(&hub, Arc::clone(&config), only_pairing());
    let refused = dial::open(&address, &paired, WAIT).unwrap_err();
    assert!(!dial::is_unpaired(&refused), "it comes again with the same key");
    assert!(matches!(opened.join().unwrap(), Ok(Admission::Refused(_))));
    let code = hub.network().book().open_pairing().unwrap().code;
    let (address, opened) = admission(&hub, config, only_pairing());
    let new = dial::pair(&address, &code, "iPhone", WAIT).unwrap();
    assert!(matches!(opened.join().unwrap(), Ok(Admission::Paired { .. })));
    assert_eq!(hub.network().book().peer(&new.device).unwrap().kind, DeviceKind::Phone);
    assert!(hub.network().book().pairing().is_none(), "the code is spent");
}

#[test]
fn a_machine_that_holds_its_share_of_places_gets_no_further_one() {
    let dir = ide_core::testing::Scratch::new("net-share");
    let hub = hub(dir.path());
    let credentials = pair_device(&hub, DeviceKind::Phone, devices::now());
    let here = "::1".parse().unwrap();
    let held: Vec<slots::Slot> = std::iter::from_fn(|| hub.network().slots().take(here, true)).collect();
    assert_eq!(held.len(), 4);
    let doors = Doors::of(&hub);
    assert!(dial::open(&doors.address, &credentials, WAIT).is_err());
    drop(held);
    assert!(dial::open(&doors.address, &credentials, WAIT).is_ok());
}

/// What a client gets that says it is the Mac app and connects as a device of `kind`: the kind the server counts it as,
/// whether a report of its windows counts, and whether a workspace it trusts is the iPhone's doing.
fn as_mac(kind: DeviceKind) -> (ClientKind, bool, bool) {
    let dir = ide_core::testing::Scratch::new("net-origin");
    let hub = hub(dir.path());
    let credentials = pair_device(&hub, kind, devices::now());
    let doors = Doors::of(&hub);
    let client = Client::remote(&doors.address, &credentials, ClientKind::Mac, "1").unwrap();
    let reported = crate::connection::take_report(&hub, 1, Report::default()).is_ok();
    let new = NewWorkspace {
        folder: dir.path().to_path_buf(),
        name: None,
        make_folder: false,
        trust: true,
    };
    let Ok(Reply::Workspace(entry)) = client.call(Call::CreateWorkspace(new), WAIT) else {
        panic!("no workspace");
    };
    assert!(entry.trusted);
    assert_eq!(
        entry.trusted_by,
        Some(hub.connected().get(1).unwrap().origin().actor()),
        "the device, not what its client says (E485)"
    );
    let entry_on_phone = entry.trusted_on_phone();
    assert_eq!(entry.trusted_by.unwrap().device, Some(credentials.device));
    (hub.clients()[0].kind.clone(), reported, entry_on_phone)
}

#[test]
fn what_a_device_is_decides_and_not_what_it_says() {
    let (kind, reported, on_phone) = as_mac(DeviceKind::Phone);
    assert_eq!(kind, ClientKind::Bridge);
    assert!(!reported, "its windows and what runs there untrusted count for nothing");
    assert!(on_phone, "its trust does not count as the Mac's");
    let (kind, reported, on_phone) = as_mac(DeviceKind::Mac);
    assert_eq!(kind, ClientKind::Mac);
    assert!(reported);
    assert!(!on_phone);
}
