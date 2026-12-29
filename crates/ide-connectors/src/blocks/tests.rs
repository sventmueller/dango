use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ide_core::testing::{Scratch, scratch};
use ide_net::{Download, Reply};
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{Value, json};

use super::*;
use crate::recipe::SignIn;
use crate::wire::{Kind, State as Condition};

pub(crate) const LIST: &str = "https://lists.example/blocked.json";
pub(crate) const START: u64 = 1_700_000_000;

/// Where a list is published, and the time.
pub(crate) struct Place {
    list: Mutex<Option<(Vec<u8>, String)>>,
    status: AtomicU64,
    asked: AtomicU64,
    now: Arc<AtomicU64>,
}

fn pair(seed: u8) -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap()
}

impl Place {
    pub(crate) fn new() -> Arc<Place> {
        Arc::new(Place {
            list: Mutex::default(),
            status: AtomicU64::new(200),
            asked: AtomicU64::new(0),
            now: Arc::new(AtomicU64::new(START)),
        })
    }

    pub(crate) fn blocks(&self, folder: &Path) -> Blocks {
        let source = Source::new(LIST, &STANDARD.encode(pair(1).public_key()));
        let now = Arc::clone(&self.now);
        Blocks::open(folder, source, Box::new(move || now.load(Ordering::SeqCst)))
    }

    fn put(&self, seed: u8, list: &Value) {
        let text = list.to_string().into_bytes();
        let signature = STANDARD.encode(pair(seed).sign(&text));
        *self.list.lock().unwrap() = Some((text, signature));
    }

    pub(crate) fn publish(&self, number: u64, blocked: &Value) {
        self.put(1, &json!({"purpose": PURPOSE, "number": number, "blocked": blocked}));
    }

    pub(crate) fn pass(&self, days: u64) {
        self.now.fetch_add(days * DAY, Ordering::SeqCst);
    }
}

impl Net for Place {
    fn get(&self, _: &str, _: &str) -> io::Result<Download> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn once(&self, request: &Request) -> io::Result<Reply> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let list = self.list.lock().unwrap().clone();
        let (text, signature) = list.ok_or(io::ErrorKind::ConnectionRefused)?;
        let body = if request.url == LIST {
            text
        } else {
            signature.into_bytes()
        };
        Ok(Reply {
            status: u16::try_from(self.status.load(Ordering::SeqCst)).unwrap(),
            headers: vec![("location".into(), "https://other.example/".into())],
            length: None,
            body: Box::new(io::Cursor::new(body)),
        })
    }
}

struct Scene {
    folder: Scratch,
    place: Arc<Place>,
    blocks: Blocks,
}

fn scene(name: &str) -> Scene {
    let (folder, place) = (scratch(name), Place::new());
    let blocks = place.blocks(folder.path());
    Scene { folder, place, blocks }
}

impl Scene {
    fn load(&self) -> Result<bool, String> {
        let place = Arc::clone(&self.place);
        self.blocks.load(|| place).map_err(|why| why.to_string())
    }

    fn kind(&self, connection: &Connection) -> Option<Held> {
        self.blocks.hold(connection).map(|hold| hold.kind)
    }
}

fn connection(id: &str, recipe: Option<&str>) -> Connection {
    Connection {
        id: id.into(),
        name: id.into(),
        address: "https://mcp.example".into(),
        kind: Kind::Mcp,
        program: None,
        mail: None,
        database: None,
        recipe: recipe.map(str::to_owned),
        sign_in: SignIn::None,
        target: None,
        account: String::new(),
        projects: None,
        actions: Vec::new(),
        settings: BTreeMap::new(),
        state: Condition::Connected,
    }
}

fn linear() -> Connection {
    connection("a", Some("linear"))
}

#[test]
fn a_list_blocks_the_recipes_and_versions_it_names_and_nothing_else() {
    let scene = scene("blocks-names");
    scene.place.publish(
        3,
        &json!([{"recipe": "linear", "versions": [1], "why": "It leaks"}, {"recipe": "sentry", "versions": [99], "why": "x"},
            {"recipe": "gone", "versions": [7], "why": "Old"}]),
    );
    assert_eq!(scene.load(), Ok(true));
    let hold = scene.blocks.hold(&linear()).unwrap();
    assert_eq!((hold.kind, hold.why.as_str()), (Held::Blocked, "It leaks"));
    assert_eq!(scene.kind(&connection("b", Some("sentry"))), None, "another version");
    let unknown = connection("c", Some("gone"));
    assert_eq!(scene.kind(&unknown), Some(Held::Blocked), "its version is not known");
    assert_eq!(scene.kind(&connection("d", None)), None);
    assert!(scene.blocks.release(&linear()).is_err());
    assert!(scene.blocks.may_connect(&linear()).is_err());
    let again = scene.place.blocks(scene.folder.path());
    assert_eq!(again.hold(&linear()), Some(hold), "it is kept");
}

#[test]
fn what_another_key_signed_or_was_signed_for_something_else_is_no_list() {
    let scene = scene("blocks-signature");
    let list = json!({"purpose": PURPOSE, "number": 1, "blocked": []});
    scene.place.put(2, &list);
    assert!(scene.load().unwrap_err().contains("signature"));
    scene
        .place
        .put(1, &json!({"purpose": "update", "number": 1, "blocked": []}));
    scene.place.pass(1);
    assert!(scene.load().unwrap_err().contains("no block list"));
    scene.place.put(1, &list);
    if let Some((text, _)) = scene.place.list.lock().unwrap().as_mut() {
        text.push(b' ');
    }
    scene.place.pass(1);
    assert!(scene.load().unwrap_err().contains("signature"));
    scene.place.pass(12);
    assert_eq!(scene.kind(&linear()), Some(Held::Writing), "none of them was fresh");
}

#[test]
fn an_older_number_is_never_taken_also_after_a_restart() {
    let mut scene = scene("blocks-number");
    scene.place.publish(5, &json!([{"recipe": "linear", "why": "Bad"}]));
    assert_eq!(scene.load(), Ok(true));
    scene.blocks = scene.place.blocks(scene.folder.path());
    scene.place.publish(4, &json!([]));
    scene.place.pass(1);
    assert!(scene.load().unwrap_err().contains("older"));
    scene.place.publish(5, &json!([]));
    scene.place.pass(1);
    assert!(scene.load().unwrap_err().contains("two lists"));
    assert_eq!(scene.kind(&linear()), Some(Held::Blocked));
    scene.place.publish(6, &json!([]));
    scene.place.pass(1);
    assert_eq!((scene.load(), scene.kind(&linear())), (Ok(true), None));
}

#[test]
fn it_is_loaded_daily_and_after_a_failure_every_hour() {
    let scene = scene("blocks-daily");
    assert!(scene.load().is_err());
    assert_eq!(scene.load(), Ok(false), "too soon");
    scene.place.publish(1, &json!([]));
    scene.place.now.fetch_add(HOUR, Ordering::SeqCst);
    assert_eq!(scene.load(), Ok(true));
    let asked = scene.place.asked.load(Ordering::SeqCst);
    scene.place.now.fetch_add(DAY - 1, Ordering::SeqCst);
    assert_eq!(scene.load(), Ok(false));
    assert_eq!(scene.place.asked.load(Ordering::SeqCst), asked);
    scene.place.now.fetch_add(1, Ordering::SeqCst);
    assert_eq!(scene.load(), Ok(true), "the same list again is fresh");
}

#[test]
fn a_redirect_and_a_list_without_end_are_refused() {
    let scene = scene("blocks-fetch");
    scene.place.publish(1, &json!([]));
    scene.place.status.store(302, Ordering::SeqCst);
    assert!(scene.load().unwrap_err().contains("302"));
    assert_eq!(scene.place.asked.load(Ordering::SeqCst), 1, "nobody follows it");
    scene.place.status.store(200, Ordering::SeqCst);
    let long = "x".repeat(usize::try_from(ide_product::LONGEST_BLOCK_LIST).unwrap());
    scene.place.publish(1, &json!([{"recipe": "linear", "why": long}]));
    scene.place.pass(1);
    assert!(scene.load().unwrap_err().contains("larger"));
}

#[test]
fn without_a_fresh_list_writing_pauses_after_14_days_and_recipes_and_programs_after_30() {
    let mut scene = scene("blocks-days");
    let own = connection("own", None);
    scene.place.now.fetch_add(14 * DAY - 1, Ordering::SeqCst);
    // The days before the first list count from the first start.
    scene.blocks = scene.place.blocks(scene.folder.path());
    assert_eq!(scene.kind(&linear()), None);
    scene.place.now.fetch_add(1, Ordering::SeqCst);
    for connection in [&linear(), &own] {
        let hold = scene.blocks.hold(connection).unwrap();
        assert_eq!((hold.kind, hold.since), (Held::Writing, Some(START)));
        assert!(scene.blocks.check(connection, true).is_err());
        assert!(scene.blocks.check(connection, false).is_ok());
    }
    scene.place.pass(16);
    assert_eq!(scene.kind(&linear()), Some(Held::All));
    assert!(scene.blocks.check(&linear(), false).is_err());
    assert_eq!(scene.kind(&own), Some(Held::Writing), "nobody checked it anyway");
    let program = Connection {
        kind: Kind::Program,
        ..connection("program", None)
    };
    assert_eq!(scene.kind(&program), Some(Held::All));
    scene.place.publish(1, &json!([]));
    assert_eq!(scene.load(), Ok(true));
    assert_eq!((scene.kind(&linear()), scene.kind(&own)), (None, None));
}

#[test]
fn a_release_holds_for_one_connection_as_far_as_it_paused_and_until_the_next_list() {
    let scene = scene("blocks-release");
    let other = connection("b", Some("sentry"));
    scene.place.pass(14);
    scene.blocks.release(&linear()).unwrap();
    assert_eq!(scene.kind(&linear()), Some(Held::Released));
    assert!(scene.blocks.check(&linear(), true).is_ok());
    assert_eq!(scene.kind(&other), Some(Held::Writing));
    scene.place.pass(16);
    assert_eq!(scene.kind(&linear()), Some(Held::All), "that was not released");
    scene.blocks.release(&linear()).unwrap();
    let again = scene.place.blocks(scene.folder.path());
    assert!(again.check(&linear(), true).is_ok(), "it is kept");
    assert!(again.check(&other, false).is_err());
    scene.place.publish(1, &json!([]));
    assert_eq!(scene.load(), Ok(true));
    scene.place.pass(14);
    assert_eq!(scene.kind(&linear()), Some(Held::Writing), "it pauses anew");
}

#[test]
fn a_kept_list_somebody_changed_pauses_all_until_a_new_one_comes() {
    let mut scene = scene("blocks-changed");
    scene.place.publish(2, &json!([{"recipe": "linear", "why": "Bad"}]));
    assert_eq!(scene.load(), Ok(true));
    let file = scene.folder.path().join(FILE);
    let text = std::fs::read_to_string(&file).unwrap().replace("linear", "nobody");
    std::fs::write(&file, text).unwrap();
    scene.blocks = scene.place.blocks(scene.folder.path());
    assert_eq!(scene.kind(&linear()), Some(Held::All));
    assert_eq!((scene.load(), scene.kind(&linear())), (Ok(true), Some(Held::Blocked)));
}

#[test]
fn without_an_address_nothing_is_kept_asked_or_paused() {
    let folder = scratch("blocks-inert");
    let blocks = Blocks::open(folder.path(), Source::new("", "key"), Box::new(|| u64::MAX));
    assert!(!blocks.is_in_force());
    assert!(!blocks.load(|| panic!("nothing is asked")).unwrap());
    assert_eq!(blocks.hold(&linear()), None);
    assert!(!folder.path().join(FILE).exists());
}

#[test]
fn the_key_of_this_build_is_one() {
    let source = Source::new(LIST, ide_product::UPDATE_PUBLIC_KEY).unwrap();
    assert_eq!(STANDARD.decode(source.key).unwrap().len(), 32);
}

#[test]
fn a_peer_reads_a_connection_without_a_hold_and_one_with_a_newer_kind() {
    let mut told = serde_json::to_value(linear().listed()).unwrap();
    assert!(told.get("hold").is_none());
    told["hold"] = json!({"kind": "brand_new", "more": 1});
    let listed: Listed = serde_json::from_value(told).unwrap();
    let hold = listed.hold.unwrap();
    assert!(hold.kind == Held::Unknown && hold.stops(false));
}
