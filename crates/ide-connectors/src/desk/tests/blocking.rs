use super::*;
use crate::blocks::tests::{LIST, Place};
use crate::wire::Held;

/// A desk with the shop connected by a recipe, whose block list is at the place.
fn watched(name: &str) -> (Scene, Arc<Place>, String) {
    let mut scene = scene(name, open());
    let place = Place::new();
    // The desk has begun to count the days of the app's own list in its folder.
    let folder = scene.folder.path().join("list");
    std::fs::create_dir(&folder).unwrap();
    scene.desk.blocks = place.blocks(&folder);
    let (shop, list) = (Arc::clone(&scene.shop), Arc::clone(&place));
    scene.desk.dial = Box::new(move |_, _| {
        Arc::new(Both {
            shop: Arc::clone(&shop),
            list: Arc::clone(&list),
        })
    });
    let Step::Done { id } = scene.connect(Service::Recipe("context7".into())) else {
        panic!("it wants no sign-in");
    };
    scene.set(&id, &[("search", Setting::Reads), ("post", Setting::Asks)]);
    (scene, place, id)
}

struct Both {
    shop: Arc<Shop>,
    list: Arc<Place>,
}

impl Net for Both {
    fn get(&self, _: &str, _: &str) -> io::Result<Download> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn once(&self, request: &Request) -> io::Result<Reply> {
        if request.url.starts_with(LIST) {
            self.list.once(request)
        } else {
            self.shop.once(request)
        }
    }
}

fn held(scene: &Scene) -> Option<Held> {
    let list = scene.desk.list();
    list.connections[0].hold.as_ref().map(|hold| hold.kind)
}

fn is_held<T>(result: Result<T, NotUsed>, kind: Held) -> bool {
    matches!(result, Err(NotUsed::Held(hold)) if hold.kind == kind)
}

#[test]
fn a_blocked_recipe_is_off_after_the_next_load_also_for_a_use_agreed_to_before() {
    let (scene, place, id) = watched("desk-blocked");
    place.publish(1, &json!([]));
    scene.desk.look_for_blocks();
    let agreed = scene.want("search").unwrap();
    place.publish(2, &json!([{"recipe": "context7", "why": "It leaks."}]));
    place.pass(1);
    assert!(scene.want("search").is_ok(), "not loaded yet");
    scene.desk.look_for_blocks();
    assert_eq!(held(&scene), Some(Held::Blocked));
    // Not even its actions are read again.
    scene.desk.read.lock().unwrap().clear();
    assert!(is_held(scene.want("search"), Held::Blocked));
    assert!(is_held(scene.desk.carry_out(&agreed, "Thread 1"), Held::Blocked));
    assert!(scene.shop.calls.lock().unwrap().is_empty());
    assert!(scene.desk.read.lock().unwrap().is_empty());
    let why = scene.want("post").unwrap_err().to_string();
    assert!(why.contains("It leaks. The user"), "{why}");

    let ask = |call: Call| scene.desk.answer(call);
    assert!(ask(Call::LiftPause { id: id.clone() }).is_err());
    let again = Call::Again {
        id: id.clone(),
        key: None,
        client: None,
        confirmed: false,
    };
    assert!(ask(again).is_err());
    let anew = Call::Connect {
        service: Service::Recipe("context7".into()),
        name: String::new(),
        projects: None,
        key: None,
        client: None,
        variables: BTreeMap::new(),
        confirmed: false,
    };
    assert!(ask(anew).is_err());
    assert!(ask(Call::Disconnect { id }).is_ok(), "it can still be taken away");
}

#[test]
fn a_connection_pauses_step_by_step_until_the_user_releases_it() {
    let (scene, place, id) = watched("desk-paused");
    let post = scene.want("post").unwrap();
    place.pass(14);
    assert!(is_held(scene.want("post"), Held::Writing));
    assert!(is_held(scene.desk.carry_out(&post, "Thread 1"), Held::Writing));
    assert!(
        !scene.use_it("search").unwrap().failed,
        "the user said that it only reads"
    );
    place.pass(16);
    assert!(is_held(scene.want("search"), Held::All));
    let Answer::List(list) = scene.desk.answer(Call::LiftPause { id }).unwrap() else {
        panic!("it answers the list");
    };
    let hold = list.connections[0].hold.clone().unwrap();
    assert!(hold.kind == Held::Released && hold.since.is_some());
    assert!(!scene.use_it("search").unwrap().failed && !scene.use_it("post").unwrap().failed);
}
