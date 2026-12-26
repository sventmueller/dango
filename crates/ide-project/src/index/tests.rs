use std::sync::mpsc::channel;

use super::*;
use crate::testing::{compute_factor, git, one, scratch, walk_factor, write};

/// `dirs` folders of `per_dir` files each, plus as many again below an ignored folder.
fn generate(name: &str, dirs: usize, per_dir: usize) -> ide_core::testing::Scratch {
    let root = scratch(name);
    write(&root, ".gitignore", "build/\n");
    for d in 0..dirs {
        for top in ["src", "build"] {
            let dir = root.join(format!("{top}/module{d}"));
            fs::create_dir_all(&dir).unwrap();
            for f in 0..per_dir {
                fs::write(dir.join(format!("file{f}.rs")), "").unwrap();
            }
        }
    }
    root
}

/// Indexes `root` within `budget` and queries it within a tenth of that, with a query every file matches.
fn assert_within(files: usize, budget: Duration, root: &Path) {
    let builds = if files > 100_000 { 3 } else { 5 };
    let mut times = Vec::new();
    let mut built = None;
    for _ in 0..builds {
        let started = Instant::now();
        let index = FileIndex::build(root, &Cancel::new()).unwrap();
        times.push(started.elapsed());
        built = Some(index);
    }
    let index = built.unwrap();
    ide_core::perf::durations(&format!("ide-project: indexing {files} files"), &times);
    times.sort();
    let took = times[times.len() / 2];
    assert_eq!(index.len(), files + 1);
    assert!(index.files().all(|f| !f.starts_with("build/")));
    assert!(
        took < budget * walk_factor(),
        "{files} files took {took:?}, budget {budget:?}"
    );
    // The best of several runs, so other processes competing for the cores do not fail the bound.
    let queried = (0..5)
        .map(|_| {
            let started = Instant::now();
            let hits = index.query("srcfile", 50, &Cancel::new());
            assert_eq!(hits.len(), 50);
            started.elapsed()
        })
        .min()
        .unwrap_or_default();
    ide_core::perf::durations(&format!("ide-project: querying {files} files, best of 5"), &[queried]);
    assert!(
        queried < budget / 10 * compute_factor(),
        "{files} files queried in {queried:?}"
    );
    eprintln!("{files} files: indexed in {took:?}, queried in {queried:?}");
}

#[test]
#[ignore = "a timing budget (E25), run by make perf on an idle Mac"]
fn twenty_thousand_files_index_within_a_tenth_of_the_budget_for_two_hundred_thousand() {
    let root = generate("index-20k", 200, 100);
    assert_within(20_000, Duration::from_millis(100), &root);
}

#[test]
#[ignore = "writes 400 000 files; run by make perf"]
fn two_hundred_thousand_files_index_within_a_second() {
    let root = generate("index-200k", 2_000, 100);
    assert_within(200_000, Duration::from_secs(1), &root);
}

#[test]
fn a_query_ranks_hits_and_reports_where_they_matched() {
    let root = generate("index-query", 50, 20);
    write(&root, "README.md", "");
    let index = FileIndex::build(&root, &Cancel::new()).unwrap();
    let hits = index.query("module7 file12", 5, &Cancel::new());
    assert_eq!(hits[0].path, "src/module7/file12.rs");
    assert_eq!(hits.len(), 5);
    assert!(hits.windows(2).all(|w| w[0].score >= w[1].score));
    let readme = index.query("readme", 1, &Cancel::new());
    assert_eq!(
        (readme[0].path.as_str(), readme[0].ranges.clone()),
        ("README.md", one(0..6))
    );
    assert!(index.query("", 10, &Cancel::new()).is_empty());
    let cancelled = Cancel::new();
    cancelled.cancel();
    assert!(index.query("file", 10, &cancelled).is_empty());
    assert_eq!(
        FileIndex::build(&root, &cancelled).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
}

#[test]
fn an_index_git_did_not_write_again_is_not_read_but_its_files_are_looked_for() {
    let root = scratch("index-version");
    git(&root, &["init", "-q"]);
    write(&root, ".gitignore", "*.log\n");
    write(&root, "kept.log", "");
    write(&root, "other.log", "");
    git(&root, &["add", "-f", "kept.log"]);
    let mut index = FileIndex::build(&root, &Cancel::new()).unwrap();
    let in_git = || {
        WatchEvent::Changed(Changes {
            git_changed: true,
            ..Changes::default()
        })
    };
    index.files.retain(|file| &**file != "kept.log");
    index.tracked.push("not in the index".into());
    index.apply(&in_git(), &Cancel::new()).unwrap();
    assert!(index.contains("kept.log"), "a tracked file that is on disk");
    assert!(index.is_tracked("not in the index"), "the index was not read");
    git(&root, &["add", "-f", "other.log"]);
    index.apply(&in_git(), &Cancel::new()).unwrap();
    assert!(index.contains("other.log") && !index.is_tracked("not in the index"));
}

#[test]
fn changes_from_the_watcher_add_and_remove_files_and_whole_folders() {
    let root = generate("index-patch", 3, 3);
    let mut index = FileIndex::build(&root, &Cancel::new()).unwrap();
    write(&root, "src/module0/new.rs", "");
    fs::remove_file(root.join("src/module1/file0.rs")).unwrap();
    fs::remove_dir_all(root.join("src/module2")).unwrap();
    write(&root, "src/fresh/deep/x.rs", "");
    write(&root, "build/module0/ignored.rs", "");
    let changes = Changes {
        dirs: [
            root.join("src/module0"),
            root.join("src/module1"),
            root.join("src"),
            root.join("build/module0"),
        ]
        .into(),
        ..Changes::default()
    };
    index.apply(&WatchEvent::Changed(changes), &Cancel::new()).unwrap();
    assert!(index.contains("src/module0/new.rs"));
    assert!(!index.contains("src/module1/file0.rs"));
    assert!(index.contains("src/module1/file1.rs"));
    assert!(!index.files().any(|f| f.starts_with("src/module2/")));
    assert!(index.contains("src/fresh/deep/x.rs"));
    assert!(!index.files().any(|f| f.starts_with("build/")));
    let mut sorted: Vec<&str> = index.files().collect();
    sorted.sort_unstable();
    assert_eq!(sorted, index.files().collect::<Vec<_>>());
}

#[test]
fn a_folder_moved_in_whole_and_a_changed_ignore_file_are_read_again() {
    let root = generate("index-subtree", 2, 2);
    let mut index = FileIndex::build(&root, &Cancel::new()).unwrap();
    fs::remove_file(root.join("src/module0/file0.rs")).unwrap();
    write(&root, "src/module0/replaced.rs", "");
    let changes = Changes {
        subtrees: [root.join("src/module0")].into(),
        ..Changes::default()
    };
    index.apply(&WatchEvent::Changed(changes), &Cancel::new()).unwrap();
    assert!(index.contains("src/module0/replaced.rs"));
    assert!(!index.contains("src/module0/file0.rs"));

    write(&root, ".gitignore", "build/\nsrc/module1/\n");
    let changes = Changes {
        rules_changed: true,
        ..Changes::default()
    };
    index.apply(&WatchEvent::Changed(changes), &Cancel::new()).unwrap();
    assert!(!index.files().any(|f| f.starts_with("src/module1/")));
}

#[test]
fn quick_open_answers_after_indexing_and_follows_the_watcher() {
    let root = generate("index-service", 5, 5);
    let (indexed, built) = channel();
    let quick = QuickOpen::start(&root, move |i| indexed.send(i).unwrap()).unwrap();
    let (sender, answers) = channel();
    quick.query("module3 file4", 3, move |hits| sender.send(hits).unwrap());
    let hits = answers.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(hits[0].path, "src/module3/file4.rs");
    assert_eq!(built.recv_timeout(Duration::from_secs(10)).unwrap().files, 26);

    drop(quick);

    // Without its threads the changes and the queries come in the order of the calls.
    let quick = QuickOpen {
        shared: Arc::new(Shared::new(&root).unwrap()),
    };
    let work = || quick.shared.apply(quick.shared.next_work().unwrap(), &|_| {});
    work();
    write(&root, "src/module3/brand_new.rs", "");
    quick.changed(&WatchEvent::Changed(Changes {
        dirs: [root.join("src/module3")].into(),
        ..Changes::default()
    }));
    work();
    let index = quick.shared.index.read().unwrap();
    let hits = index.as_ref().unwrap().query("brandnew", 1, &Cancel::new());
    assert_eq!(hits[0].path, "src/module3/brand_new.rs");
}

#[test]
fn changes_a_panic_cut_short_are_made_up_for_by_walking_again() {
    let root = generate("index-repair", 2, 2);
    let (indexed, built) = channel();
    let quick = QuickOpen::start(&root, move |i| indexed.send(i).unwrap()).unwrap();
    built.recv_timeout(Duration::from_secs(10)).unwrap();
    write(&root, "src/module1/unheard.rs", "");
    std::thread::scope(|scope| {
        let halfway = scope.spawn(|| {
            let _pending = quick.shared.pending.lock();
            panic!("halfway through adding changes");
        });
        assert!(halfway.join().is_err());
    });
    quick.changed(&WatchEvent::Changed(Changes::default()));
    built.recv_timeout(Duration::from_secs(10)).unwrap();
    let (sender, answers) = channel();
    quick.query("unheard", 1, move |hits| sender.send(hits).unwrap());
    let hits = answers.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(hits.first().is_some_and(|h| h.path == "src/module1/unheard.rs"));
}

#[test]
fn a_rescan_reads_everything_again_and_a_folder_gone_takes_its_files_along() {
    let root = generate("index-rescan", 2, 2);
    let mut index = FileIndex::build(&root, &Cancel::new()).unwrap();
    assert_eq!(index.root(), root);
    assert!(!index.is_empty());
    assert!(index.query("file", 0, &Cancel::new()).is_empty(), "no room for any hit");

    write(&root, "src/module1/later.rs", "");
    index
        .apply(&WatchEvent::Rescan(crate::RescanReason::Dropped), &Cancel::new())
        .unwrap();
    assert!(index.contains("src/module1/later.rs"));

    fs::remove_dir_all(root.join("src/module0")).unwrap();
    write(&root, "build/fresh/hidden.rs", "");
    let changes = Changes {
        dirs: [root.join("src/module0")].into(),
        subtrees: [root.join("build/fresh")].into(),
        ..Changes::default()
    };
    index.apply(&WatchEvent::Changed(changes), &Cancel::new()).unwrap();
    assert!(
        !index.files().any(|f| f.starts_with("src/module0/")),
        "{:?}",
        index.files().collect::<Vec<_>>()
    );
    assert!(
        !index.contains("build/fresh/hidden.rs"),
        "an ignored folder that appears stays out"
    );
    assert!(index.contains("src/module1/file0.rs"));

    let empty = scratch("index-empty");
    assert!(FileIndex::build(&empty, &Cancel::new()).unwrap().is_empty());
}

#[test]
fn a_cancelled_update_leaves_the_index_as_it_was() {
    let root = generate("index-cancel", 2, 2);
    let mut index = FileIndex::build(&root, &Cancel::new()).unwrap();
    let before: Vec<String> = index.files().map(str::to_string).collect();
    write(&root, "src/added/one.rs", "");
    let cancelled = Cancel::new();
    cancelled.cancel();
    let changes = Changes {
        subtrees: [root.join("src/added")].into(),
        ..Changes::default()
    };
    let error = index.apply(&WatchEvent::Changed(changes), &cancelled).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert_eq!(index.files().collect::<Vec<_>>(), before);
}

#[test]
fn a_newer_query_replaces_one_not_yet_answered_and_a_rescan_reindexes() {
    // Enough files that the walk is still running when both queries arrive.
    let root = generate("index-replace", 40, 25);
    let (indexed, built) = channel();
    let quick = QuickOpen::start(&root, move |i| indexed.send(i).unwrap()).unwrap();
    let (sender, answers) = channel();
    let first = sender.clone();
    quick.query("module0", 1, move |_| first.send("first").unwrap());
    let second = sender.clone();
    quick.query("module1", 1, move |_| second.send("second").unwrap());
    assert_eq!(answers.recv_timeout(Duration::from_secs(10)).unwrap(), "second");
    assert!(
        answers.recv_timeout(Duration::from_millis(200)).is_err(),
        "the replaced query got no answer"
    );
    assert_eq!(built.recv_timeout(Duration::from_secs(10)).unwrap().files, 1_001);

    write(&root, "src/module2/rescanned.rs", "");
    quick.changed(&WatchEvent::Rescan(crate::RescanReason::Overflow));
    assert_eq!(
        built.recv_timeout(Duration::from_secs(10)).unwrap().files,
        1_002,
        "a rescan walks the project again"
    );
    let last = sender.clone();
    quick.query("never answered", 1, move |_| last.send("late").unwrap());
    drop(quick);
}

#[test]
fn a_project_that_cannot_be_walked_still_answers() {
    let root = generate("index-unwalked", 1, 1);
    let (indexed, built) = channel();
    let quick = QuickOpen::start(&root, move |i| indexed.send(i).unwrap()).unwrap();
    built.recv_timeout(Duration::from_secs(10)).unwrap();
    quick.shared.ready.store(false, Ordering::Release);
    *quick.shared.index.write().unwrap() = None;
    fs::remove_dir_all(&root).unwrap();
    quick.changed(&WatchEvent::Rescan(crate::RescanReason::Overflow));
    let (sender, answers) = channel();
    quick.query("file", 1, move |hits| sender.send(hits).unwrap());
    assert!(answers.recv_timeout(Duration::from_secs(10)).unwrap().is_empty());
}

#[test]
fn a_changed_folder_that_cannot_be_read_just_now_keeps_its_files() {
    use std::os::unix::fs::PermissionsExt;
    let root = generate("index-unreadable", 2, 2);
    let mut index = FileIndex::build(&root, &Cancel::new()).unwrap();
    let folder = root.join("src/module0");
    let changed = WatchEvent::Changed(Changes {
        dirs: [folder.clone()].into(),
        ..Changes::default()
    });
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o000)).unwrap();
    let applied = index.apply(&changed, &Cancel::new());
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    applied.unwrap();
    assert!(index.contains("src/module0/file0.rs"));
    fs::remove_dir_all(&folder).unwrap();
    index.apply(&changed, &Cancel::new()).unwrap();
    assert!(!index.contains("src/module0/file0.rs"));
}
