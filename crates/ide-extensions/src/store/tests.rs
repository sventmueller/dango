use std::process::{Command, Stdio};

use super::*;
use crate::testing::{put, store};
use ide_core::testing::{Scratch, scratch};

fn root() -> Scratch {
    scratch("extensions-store")
}

fn id(text: &str) -> ExtensionId {
    ExtensionId::new(text).unwrap()
}

fn versions(store: &Store) -> Vec<String> {
    let installed = store.installed().unwrap();
    installed.iter().map(|one| one.key.to_string()).collect()
}

/// The number and start of a process that ended.
fn dead() -> Process {
    let mut child = Command::new("/bin/sleep")
        .arg("30")
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id();
    let started = ide_core::system::start_time(pid).unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    Process { pid, started }
}

#[test]
fn both_apps_see_a_version_and_it_goes_with_the_last_one_that_uses_it() {
    let root = root();
    let (one, two) = (store(&root, "app.one"), store(&root, "app.two"));
    let key = put(&one, "dusk", "1.0.0");
    let seen = &two.installed().unwrap()[0];
    assert_eq!((seen.used, seen.others.len()), (Use::No, 1));
    assert_eq!(seen.others[0].app.name, "APP.ONE");
    assert!(seen.others[0].running && seen.others[0].enabled);
    two.activate(&key).unwrap();
    assert_eq!(two.used_by_others(&key.id).unwrap().len(), 1);

    let removal = one.remove(&key.id).unwrap();
    assert!(removal.deleted.is_empty());
    assert_eq!(removal.kept_for[0].app.id, "app.two");
    assert_eq!(two.installed().unwrap()[0].used, Use::On);
    let removal = two.remove(&key.id).unwrap();
    assert_eq!((removal.deleted, removal.kept_for), (vec![key.clone()], Vec::new()));
    assert!(matches!(one.activate(&key), Err(Error::NotInstalled(_))));
}

#[test]
fn an_app_that_ended_keeps_its_choice() {
    let root = root();
    let key = put(&store(&root, "app.one"), "dusk", "1.0.0");
    let two = store(&root, "app.two");
    let users = two.used_by_others(&key.id).unwrap();
    assert_eq!((users.len(), users[0].running), (1, false));
    assert!(two.sweep().unwrap().is_empty());
    assert_eq!(store(&root, "app.one").installed().unwrap()[0].used, Use::On);
}

#[test]
fn an_update_replaces_the_version_but_not_one_that_is_open() {
    let root = root();
    let (one, two) = (store(&root, "app.one"), store(&root, "app.two"));
    let old = put(&one, "dusk", "1.0.0");
    let open = one.package(&old).unwrap();
    let copy = open.clone();
    put(&one, "dusk", "1.1.0");
    assert_eq!(versions(&one), ["dusk 1.0.0", "dusk 1.1.0"]);
    drop(open);
    assert!(two.sweep().unwrap().is_empty(), "a clone holds it still");
    assert_eq!(copy.themes().unwrap().items.len(), 2);
    drop(copy);
    assert_eq!(one.sweep().unwrap(), [old]);
    assert_eq!(versions(&two), ["dusk 1.1.0"]);
}

#[test]
fn a_package_outlives_the_store_it_came_from() {
    let root = root();
    let one = store(&root, "app.one");
    let key = put(&one, "dusk", "1.0.0");
    let open = one.package(&key).unwrap();
    one.remove(&key.id).unwrap();
    drop(one);
    assert!(store(&root, "app.two").sweep().unwrap().is_empty());
    assert_eq!(open.themes().unwrap().items.len(), 2);
}

#[test]
fn what_ended_processes_left_is_cleared_and_the_version_in_use_stays() {
    let root = root();
    let one = store(&root, "app.one");
    let key = put(&one, "dusk", "1.0.0");
    let dead = dead();
    let left = root.join("staging").join(format!("{}-0a1b", dead.name()));
    fs::create_dir_all(left.join("new/package")).unwrap();
    let foreign = root.join("staging/notes");
    fs::create_dir(&foreign).unwrap();
    // The crash came after the new version was in place and before any app chose it.
    let mut unused = key.clone();
    unused.version = crate::id::Version::new("2.0.0").unwrap();
    fs::create_dir_all(one.folder(&unused).join(PACKAGE)).unwrap();
    let running = Running {
        app: "app.one".into(),
        process: dead,
        held: vec![unused.clone()],
    };
    atomic_write::write_json(&dead.file_in(&root.join("running")), &running).unwrap();

    let two = store(&root, "app.two");
    assert!(!left.exists() && foreign.exists());
    assert!(!two.folder(&unused).exists());
    assert_eq!(
        fs::read_dir(root.join("running")).unwrap().count(),
        2,
        "the two that are open"
    );
    assert_eq!(versions(&two), ["dusk 1.0.0"]);
    one.verify(&key).unwrap();
}

#[test]
fn changed_files_are_noticed_and_replaced_by_installing_again() {
    let root = root();
    let one = store(&root, "app.one");
    let key = put(&one, "dusk", "1.0.0");
    let theme = one.folder(&key).join("package/themes/dusk.json");
    fs::write(&theme, "{}").unwrap();
    assert!(matches!(one.package(&key), Err(Error::Damaged(found)) if found == key));
    assert_eq!(one.enabled().unwrap()[0], key, "it stays the user's choice");
    assert_eq!(put(&one, "dusk", "1.0.0"), key);
    one.package(&key).unwrap();
    assert_eq!(versions(&one), ["dusk 1.0.0"]);
}

#[test]
fn what_is_switched_off_stays_off_through_an_update() {
    let root = root();
    let one = store(&root, "app.one");
    let key = put(&one, "dusk", "1.0.0");
    one.set_enabled(&key.id, false).unwrap();
    assert!(one.enabled().unwrap().is_empty());
    let newer = put(&one, "dusk", "1.1.0");
    assert_eq!(one.installed().unwrap()[0].used, Use::Off);
    one.activate(&newer).unwrap();
    assert_eq!(one.enabled().unwrap(), [newer]);
    let missing = one.set_enabled(&id("other"), true);
    assert!(matches!(missing, Err(Error::NotInstalled(_))));
}

#[test]
fn nothing_is_deleted_while_the_other_apps_choices_cannot_be_read() {
    let root = root();
    let (one, two) = (store(&root, "app.one"), store(&root, "app.two"));
    let key = put(&one, "dusk", "1.0.0");
    fs::write(root.join("apps/app.one.json"), "{ no").unwrap();
    assert!(two.sweep().unwrap().is_empty());
    two.verify(&key).unwrap();
}

#[test]
fn what_a_newer_app_wrote_stays_in_the_choices() {
    let root = root();
    let one = store(&root, "app.one");
    let key = put(&one, "dusk", "1.0.0");
    let file = root.join("apps/app.one.json");
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    value["later"] = 1.into();
    value["extensions"]["dusk"]["pinned"] = true.into();
    atomic_write::write_json(&file, &value).unwrap();
    one.set_enabled(&key.id, false).unwrap();
    let kept: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        (&kept["later"], &kept["extensions"]["dusk"]["pinned"]),
        (&1.into(), &true.into())
    );
}

#[test]
fn two_apps_that_install_and_remove_at_once_never_lose_a_version_in_use() {
    let root = root();
    let path = root.to_path_buf();
    let apps: Vec<_> = ["app.one", "app.two"]
        .map(|app| {
            let path = path.clone();
            std::thread::spawn(move || {
                let store = store(&path, app);
                for _ in 0..8 {
                    let key = put(&store, "dusk", "1.0.0");
                    store.package(&key).unwrap().themes().unwrap();
                    store.remove(&key.id).unwrap();
                }
                put(&store, "dusk", "1.0.0")
            })
        })
        .into();
    let keys: Vec<Key> = apps.into_iter().map(|app| app.join().unwrap()).collect();
    assert_eq!(keys[0], keys[1]);
    let three = store(&root, "app.three");
    assert_eq!(three.used_by_others(&keys[0].id).unwrap().len(), 2);
    three.verify(&keys[0]).unwrap();
}

#[test]
fn an_app_id_cannot_leave_the_store() {
    let root = root();
    let one = store(&root.join("store"), "../../x/y");
    put(&one, "dusk", "1.0.0");
    assert!(root.join("store/apps/.._.._x_y.json").is_file());
}
