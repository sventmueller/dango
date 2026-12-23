use super::*;

#[test]
fn a_failed_write_leaves_the_store_as_the_file_is() {
    let dir = scratch("failed-write");
    // A folder where the file should be makes the move over it fail.
    let path = dir.join("settings.json");
    let mut store = Store::load(path.clone(), &[]);
    std::fs::create_dir_all(path.join("blocker")).unwrap();
    assert!(store.set("a", Value::from(1), &[]).is_err());
    assert_eq!(store.get("a"), None);
}

#[test]
fn a_write_the_disk_refuses_keeps_the_old_file_and_the_store_and_leaves_no_temporary_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("refused-write");
    let path = dir.join("settings.json");
    let mut store = Store::load(path.clone(), &[]);
    store.set("a", Value::from(1), &[]).unwrap();
    let before = std::fs::read(&path).unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
    let refused = store.set("a", Value::from(2), &[]);
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(store.get("a"), Some(&Value::from(1)));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn a_write_keeps_what_another_store_of_the_file_wrote_since_its_load() {
    let dir = scratch("read-modify-write");
    let path = dir.join("settings.json");
    let mut first = Store::load(path.clone(), &[]);
    let mut second = Store::load(path.clone(), &[]);
    first.set("a", Value::from(1), &[]).unwrap();
    second.set("b", Value::from(2), &[]).unwrap();
    let after = Store::load(path.clone(), &[]);
    assert_eq!(after.get("a"), Some(&Value::from(1)));
    assert_eq!(after.get("b"), Some(&Value::from(2)));
    second.remove("a", &[]).unwrap();
    assert_eq!(Store::load(path, &[]).get("a"), None);
}

use crate::explain::Explain;
pub(crate) use crate::testing::scratch;
use crate::testing::{Deterministic, deterministic};

fn rename_size(values: &mut Map<String, Value>) {
    if let Some(size) = values.remove("size") {
        values.insert("fontSize".into(), size);
    }
}

#[test]
fn a_missing_file_is_an_empty_store_that_writes_itself() {
    let scratch_dir = scratch("missing");
    let path = scratch_dir.join("nested/settings.json");
    let mut store = Store::load(path.clone(), &[]);
    assert!(store.get("anything").is_none());
    store.set("a", Value::from(1), &[]).unwrap();
    let again = Store::load(path, &[]);
    assert_eq!(again.get("a"), Some(&Value::from(1)));
    assert_eq!(again.get(VERSION_FIELD), Some(&Value::from(1)));
}

#[test]
fn an_older_file_is_migrated_and_written_with_the_new_version() {
    let scratch_dir = scratch("migrate");
    let path = scratch_dir.join("settings.json");
    std::fs::write(&path, r#"{"version": 1, "size": 13}"#).unwrap();
    let migrations: &[Migration] = &[rename_size];
    let mut store = Store::load(path.clone(), migrations);
    assert_eq!(store.get("fontSize"), Some(&Value::from(13)));
    assert!(store.get("size").is_none());
    store.set("other", Value::Bool(true), migrations).unwrap();
    let written: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(written[VERSION_FIELD], Value::from(2));
}

#[test]
fn a_file_from_a_newer_version_is_read_but_never_overwritten() {
    let scratch_dir = scratch("newer");
    let path = scratch_dir.join("settings.json");
    let original = r#"{"version": 9, "future": "kept"}"#;
    std::fs::write(&path, original).unwrap();
    let mut store = Store::load(path.clone(), &[]);
    assert_eq!(store.get("future"), Some(&Value::from("kept")));
    assert_eq!(store.locked(), Some(Locked::Newer));
    assert!(store.set("x", Value::from(1), &[]).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
}

#[test]
fn a_damaged_file_reads_as_empty_and_is_left_for_the_user_to_mend() {
    let scratch_dir = scratch("damaged");
    let path = scratch_dir.join("settings.json");
    std::fs::write(&path, "{ not json").unwrap();
    let mut store = Store::load(path.clone(), &[]);
    assert!(store.get("anything").is_none());
    assert_eq!(store.locked(), Some(Locked::Damaged));
    assert!(store.set("a", Value::from("b"), &[]).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
}

#[test]
fn an_empty_file_left_by_a_power_loss_reads_as_empty_and_is_written_again() {
    let scratch_dir = scratch("empty");
    let path = scratch_dir.join("settings.json");
    for torn in ["", "\n  \n", "\0\0\0\0"] {
        std::fs::write(&path, torn).unwrap();
        let mut store = Store::load(path.clone(), &[]);
        assert_eq!(store.locked(), None);
        store.set("a", Value::from(1), &[]).unwrap();
        assert_eq!(Store::load(path.clone(), &[]).get("a"), Some(&Value::from(1)));
    }
}

#[test]
fn a_file_that_cannot_be_read_is_never_overwritten() {
    use std::os::unix::fs::PermissionsExt;
    let scratch_dir = scratch("unreadable");
    let path = scratch_dir.join("settings.json");
    let original = r#"{"version": 1, "kept": true}"#;
    std::fs::write(&path, original).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o200)).unwrap();
    let mut store = Store::load(path.clone(), &[]);
    assert_eq!(store.locked(), Some(Locked::Unreadable));
    assert!(store.set("a", Value::from("b"), &[]).is_err());
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
}

#[test]
fn a_missing_file_is_written() {
    let scratch_dir = scratch("missing");
    let path = scratch_dir.join("settings.json");
    let mut store = Store::load(path.clone(), &[]);
    assert_eq!(store.locked(), None);
    store.set("a", Value::from("b"), &[]).unwrap();
    assert!(path.exists());
}

/// A store of `path` written behind by `cx`'s run queue, on a lane that refuses `refusals` times first.
fn behind_in(cx: &Deterministic, path: &Path, refusals: u32) -> Store {
    let behind = Behind::Test {
        cx: cx.clone(),
        refusals: Arc::new(std::sync::atomic::AtomicU32::new(refusals)),
    };
    Store::load_behind_on(path.to_path_buf(), &[], behind)
}

fn unwritten(path: &Path) -> bool {
    with_files(|files| files.get(path).is_some_and(Entry::unwritten))
}

#[test]
fn a_change_written_behind_shows_at_once_reaches_the_disk_and_yields_to_a_later_outside_change() {
    deterministic(8, |cx| {
        let dir = scratch("behind");
        let path = dir.join("state.json");
        let mut store = behind_in(cx, &path, 0);
        for n in 0..20 {
            store.set("n", Value::from(n), &[]).unwrap();
        }
        assert_eq!(store.get("n"), Some(&Value::from(19)));
        assert_eq!(Store::load(path.clone(), &[]).get("n"), Some(&Value::from(19)));
        assert_eq!(cx.queue().len(), 1, "one write for all twenty changes");
        assert!(!path.exists(), "nothing was written on the calling thread");
        cx.settle();
        assert!(!unwritten(&path));
        assert_eq!(on_disk(&path)["n"], Value::from(19));
        std::fs::write(&path, r#"{"version": 1, "n": "from outside"}"#).unwrap();
        assert_eq!(
            Store::load(path.clone(), &[]).get("n"),
            Some(&Value::from("from outside"))
        );
        let mut other = behind_in(cx, &path, 0);
        other.set("m", Value::from(1), &[]).unwrap();
        cx.settle();
        let written = on_disk(&path);
        assert_eq!(
            (&written["n"], &written["m"]),
            (&Value::from("from outside"), &Value::from(1))
        );
    });
}

#[test]
fn changes_written_behind_from_several_stores_in_any_order_all_reach_the_disk() {
    deterministic(32, |cx| {
        let dir = scratch("behind-any-order");
        let paths = [dir.join("settings.json"), dir.join("state.json")];
        for (n, name) in ["a", "b", "c", "d", "e", "f"].into_iter().enumerate() {
            let mut store = behind_in(cx, &paths[n % 2], 0);
            cx.spawn(move || store.set(name, Value::from(n), &[]).unwrap());
        }
        cx.settle();
        for (n, name) in ["a", "b", "c", "d", "e", "f"].into_iter().enumerate() {
            let path = &paths[n % 2];
            assert!(!unwritten(path), "seed {}", cx.seed());
            assert_eq!(on_disk(path)[name], Value::from(n), "seed {}", cx.seed());
            assert_eq!(Store::load(path.clone(), &[]).get(name), Some(&Value::from(n)));
        }
    });
}

#[test]
fn a_full_lane_leaves_a_change_written_behind_to_later_instead_of_writing_it_on_the_caller() {
    deterministic(4, |cx| {
        let dir = scratch("behind-full");
        let path = dir.join("settings.json");
        let mut store = behind_in(cx, &path, 3);
        let start = cx.clock().now();
        for n in 0..5 {
            store.set("n", Value::from(n), &[]).unwrap();
        }
        assert_eq!(store.get("n"), Some(&Value::from(4)));
        assert!(!path.exists(), "nothing was written on the calling thread");
        cx.settle();
        assert_eq!(on_disk(&path)["n"], Value::from(4));
        assert_eq!(cx.clock().now() - start, RETRY * 3, "asked again after each refusal");
    });
}

#[test]
fn a_lane_that_keeps_refusing_leaves_the_write_to_the_timer_after_its_tries() {
    let cx = Deterministic::new(0);
    let dir = scratch("behind-refused");
    let path = dir.join("settings.json");
    let mut store = behind_in(&cx, &path, u32::MAX);
    let start = cx.clock().now();
    store.set("n", Value::from(1), &[]).unwrap();
    cx.settle();
    assert_eq!(on_disk(&path)["n"], Value::from(1));
    assert_eq!(cx.clock().now() - start, RETRY * TRIES);
}

#[test]
fn a_locked_file_refuses_a_change_written_behind_at_once() {
    let dir = scratch("behind-locked");
    let path = dir.join("settings.json");
    std::fs::write(&path, "{ not json").unwrap();
    let mut store = Store::load_behind(path.clone(), &[]);
    assert!(store.set("a", Value::from(1), &[]).is_err());
    assert_eq!(Store::load(path.clone(), &[]).get("a"), None);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
}

#[test]
fn below_a_watched_folder_the_snapshot_stands_until_a_change_from_outside_is_reported() {
    let dir = scratch("watched");
    let path = dir.join("settings.json");
    let missing = dir.join("state.json");
    std::fs::write(&path, r#"{"version": 1, "a": 1}"#).unwrap();
    assert_eq!(Store::load(path.clone(), &[]).get("a"), Some(&Value::from(1)));
    std::fs::write(&path, r#"{"version": 1, "a": 2, "padding": true}"#).unwrap();
    watch(&dir);
    assert_eq!(
        Store::load(path.clone(), &[]).get("a"),
        Some(&Value::from(2)),
        "what changed before the watcher started is read again"
    );
    assert_eq!(Store::load(missing.clone(), &[]).get("b"), None);

    std::fs::write(&path, r#"{"version": 1, "a": 3, "padding": false}"#).unwrap();
    std::fs::write(&missing, r#"{"version": 1, "b": 1}"#).unwrap();
    assert_eq!(
        Store::load(path.clone(), &[]).get("a"),
        Some(&Value::from(2)),
        "no stat"
    );
    assert_eq!(Store::load(missing.clone(), &[]).get("b"), None, "no stat");
    changed_outside(&[path.as_path(), missing.as_path()]);
    assert_eq!(Store::load(path.clone(), &[]).get("a"), Some(&Value::from(3)));
    assert_eq!(Store::load(missing.clone(), &[]).get("b"), Some(&Value::from(1)));

    let mut store = Store::load(path.clone(), &[]);
    store.set("a", Value::from(4), &[]).unwrap();
    let shared = Store::load(path.clone(), &[]);
    changed_outside(&[dir.path()]);
    assert!(
        Arc::ptr_eq(&shared.values, &Store::load(path.clone(), &[]).values),
        "the app's own write is no change from outside"
    );

    unwatch(&dir);
    std::fs::write(&path, r#"{"version": 1, "a": 5}"#).unwrap();
    assert_eq!(Store::load(path, &[]).get("a"), Some(&Value::from(5)), "a stat again");
}

#[test]
fn stores_of_one_file_share_its_snapshot() {
    let dir = scratch("shared");
    let path = dir.join("settings.json");
    std::fs::write(&path, r#"{"version": 1, "a": 1}"#).unwrap();
    let first = Store::load(path.clone(), &[]);
    let second = Store::load(path, &[]);
    assert!(Arc::ptr_eq(&first.values, &second.values));
}

/// A write in place on another thread, stopped before the disk.
struct Paused {
    release: std::sync::mpsc::Sender<()>,
    writer: std::thread::JoinHandle<(Store, io::Result<()>)>,
}

impl Paused {
    /// Sets `name` through `store` and returns once its write stopped; it writes or, when `fail`, refuses on `finish`.
    fn set(mut store: Store, name: &'static str, value: Value, fail: bool) -> Paused {
        let (stopped, paused) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let writer = std::thread::spawn(move || {
            let result = store.update_writing(
                &[],
                |values| {
                    values.insert(name.to_string(), value.clone());
                },
                |path, values| {
                    stopped.send(()).unwrap();
                    released.recv_timeout(Duration::from_secs(10)).unwrap();
                    if fail {
                        Err(io::Error::other("refused"))
                    } else {
                        crate::atomic_write::write_json(path, values)
                    }
                },
            );
            (store, result)
        });
        paused.recv_timeout(Duration::from_secs(10)).unwrap();
        Paused { release, writer }
    }

    fn finish(self) -> (Store, io::Result<()>) {
        self.release.send(()).unwrap();
        self.writer.join().unwrap()
    }
}

fn on_disk(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn a_reader_during_a_paused_write_in_place_sees_the_confirmed_values_until_the_write_is_on_disk() {
    let dir = scratch("paused-write");
    let path = dir.join("settings.json");
    Store::load(path.clone(), &[]).set("a", Value::from(1), &[]).unwrap();
    let paused = Paused::set(Store::load(path.clone(), &[]), "a", Value::from(2), false);
    assert_eq!(Store::load(path.clone(), &[]).get("a"), Some(&Value::from(1)));
    let reader = path.clone();
    let parallel = std::thread::spawn(move || Store::load(reader, &[]).get("a").cloned());
    assert_eq!(parallel.join().unwrap(), Some(Value::from(1)));
    let (store, result) = paused.finish();
    result.unwrap();
    assert_eq!(store.get("a"), Some(&Value::from(2)));
    assert_eq!(Store::load(path.clone(), &[]).get("a"), Some(&Value::from(2)));
    assert_eq!(on_disk(&path)["a"], Value::from(2));
}

#[test]
fn a_failed_write_in_place_keeps_the_confirmed_values_for_every_store() {
    let dir = scratch("failed-paused-write");
    let path = dir.join("settings.json");
    Store::load(path.clone(), &[]).set("a", Value::from(1), &[]).unwrap();
    let paused = Paused::set(Store::load(path.clone(), &[]), "a", Value::from(2), true);
    assert_eq!(Store::load(path.clone(), &[]).get("a"), Some(&Value::from(1)));
    let (store, result) = paused.finish();
    assert!(result.is_err());
    assert_eq!(store.get("a"), Some(&Value::from(1)));
    assert_eq!(Store::load(path.clone(), &[]).get("a"), Some(&Value::from(1)));
    assert_eq!(on_disk(&path)["a"], Value::from(1));
}

#[test]
fn a_change_behind_during_a_paused_write_in_place_shows_at_once_and_outlives_its_end() {
    for fail in [false, true] {
        let dir = scratch("behind-during-write");
        let path = dir.join("settings.json");
        Store::load(path.clone(), &[]).set("a", Value::from(1), &[]).unwrap();
        let paused = Paused::set(Store::load(path.clone(), &[]), "a", Value::from(2), fail);
        let cx = Deterministic::new(0);
        let mut behind = behind_in(&cx, &path, 0);
        behind.set("b", Value::from(3), &[]).unwrap();
        assert_eq!(behind.get("b"), Some(&Value::from(3)));
        let seen = Store::load(path.clone(), &[]);
        assert_eq!(
            (seen.get("a"), seen.get("b")),
            (Some(&Value::from(1)), Some(&Value::from(3)))
        );
        let (_, result) = paused.finish();
        assert_eq!(result.is_err(), fail);
        let a = if fail { 1 } else { 2 };
        let seen = Store::load(path.clone(), &[]);
        assert_eq!(
            (seen.get("a"), seen.get("b")),
            (Some(&Value::from(a)), Some(&Value::from(3)))
        );
        cx.settle();
        let written = on_disk(&path);
        assert_eq!((&written["a"], &written["b"]), (&Value::from(a), &Value::from(3)));
    }
}

#[test]
fn a_change_written_behind_that_does_not_reach_the_disk_is_told_with_the_names_that_fall_back() {
    let cx = Deterministic::new(0);
    let dir = scratch("behind-unwritten");
    let path = dir.join("settings.json");
    let mut store = behind_in(&cx, &path, 0);
    store.set("kept", Value::from(1), &[]).unwrap();
    cx.settle();
    let told = Arc::new(Mutex::new(Vec::new()));
    let (heard, watched) = (told.clone(), path.clone());
    crate::settings::on_unwritten(move |path, names, error| {
        if path == watched {
            heard
                .lock()
                .unwrap()
                .push((names.to_vec(), error.to_string().is_empty()));
        }
    });
    store.set("lost", Value::from(2), &[]).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir_all(path.join("blocker")).unwrap();
    cx.settle();
    let names = vec!["kept".to_string(), "lost".to_string()];
    assert_eq!(*told.lock().unwrap(), [(names, false)]);
    assert_eq!(Store::load(path, &[]).get("lost"), None);
}

#[test]
fn a_refused_change_tells_the_user_which_file_stays_as_it_is_and_why() {
    let dir = scratch("locked-words");
    let path = dir.join("settings.json");
    std::fs::write(&path, "{ not json").unwrap();
    let mut store = Store::load(path.clone(), &[]);
    let refused = store.set("a", Value::from(1), &[]).unwrap_err().explain();
    assert!(
        refused.contains(&path.display().to_string()) && refused.contains("beschädigt"),
        "{refused}"
    );
    assert!(Locked::Newer.explain().contains("neueren Version"));
    assert!(Locked::Unreadable.explain().contains("nicht lesen"));
}

#[test]
fn a_linked_file_is_written_where_it_leads_and_read_again_though_its_folder_is_watched() {
    let dir = scratch("linked");
    let (data, dotfiles) = (dir.join("data"), dir.join("dotfiles"));
    std::fs::create_dir(&data).unwrap();
    std::fs::create_dir(&dotfiles).unwrap();
    let (link, real) = (data.join("settings.json"), dotfiles.join("settings.json"));
    std::fs::write(&real, r#"{"version": 1, "a": 1}"#).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    watch(&data);
    let mut store = Store::load(link.clone(), &[]);
    store.set("b", Value::from(2), &[]).unwrap();
    assert!(crate::atomic_write::is_link(&link));
    let written: Value = serde_json::from_slice(&std::fs::read(&real).unwrap()).unwrap();
    assert_eq!((&written["a"], &written["b"]), (&Value::from(1), &Value::from(2)));

    std::fs::write(&real, r#"{"version": 1, "a": 3, "pulled": true}"#).unwrap();
    store.set("b", Value::from(4), &[]).unwrap();
    let after = Store::load(link.clone(), &[]);
    assert_eq!(
        after.get("a"),
        Some(&Value::from(3)),
        "no watcher tells of the repository"
    );
    assert_eq!(after.get("b"), Some(&Value::from(4)));

    deterministic(1, |cx| {
        let mut behind = behind_in(cx, &link, 0);
        behind.set("c", Value::from(5), &[]).unwrap();
        cx.settle();
        assert!(crate::atomic_write::is_link(&link));
        assert!(std::fs::read_to_string(&real).unwrap().contains("\"c\": 5"));
    });
    unwatch(&data);
}

#[test]
fn a_link_that_leads_nowhere_or_in_a_circle_locks_the_store_and_stays() {
    let dir = scratch("dangling");
    let (dangling, circle) = (dir.join("dangling.json"), dir.join("circle.json"));
    std::os::unix::fs::symlink("missing/settings.json", &dangling).unwrap();
    std::os::unix::fs::symlink("circle.json", &circle).unwrap();
    for link in [dangling, circle] {
        let mut store = Store::load(link.clone(), &[]);
        assert_eq!(store.locked(), Some(Locked::Unreadable));
        assert!(store.set("a", Value::from(1), &[]).is_err());
        assert!(crate::atomic_write::is_link(&link));
    }
}
