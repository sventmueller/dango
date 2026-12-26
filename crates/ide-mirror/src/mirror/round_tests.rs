use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;

use super::{chosen, unpack};
use crate::archive::tests::archive;
use crate::copy::{Round, prepare};
use crate::list::{Listed, Stat};
use crate::manifest::Kept;
use crate::testing::Local;
use crate::{Budget, Hold, Listing, Mirror, Report, Trigger};

/// A server folder of this Mac, a copy of it and what the copy reported.
struct Bench {
    server: PathBuf,
    root: PathBuf,
    local: Arc<Local>,
    mirror: Mirror,
    reports: Arc<Mutex<Vec<Report>>>,
    _dir: ide_core::testing::Scratch,
}

impl Bench {
    fn new(name: &str) -> Bench {
        Bench::with_budget(name, Budget::default())
    }

    fn with_budget(name: &str, budget: Budget) -> Bench {
        let dir = ide_core::testing::scratch(name);
        let server = dir.join("server");
        std::fs::create_dir_all(&server).unwrap();
        let root = dir.join("workspace").join("copy");
        prepare(&root).unwrap();
        let local = Arc::new(Local::new(&server));
        let reports = Arc::new(Mutex::new(Vec::new()));
        let heard = reports.clone();
        let mirror = Mirror::with_budget(
            root.clone(),
            server.to_string_lossy().into_owned(),
            local.clone(),
            budget,
            move |report| heard.lock_ignoring_poison().push(report),
        );
        Bench {
            server: server.canonicalize().unwrap(),
            root,
            local,
            mirror,
            reports,
            _dir: dir,
        }
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.server.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn copy(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.root.join(path)).ok()
    }

    fn sync(&self, trigger: Trigger) -> Vec<Report> {
        self.mirror.sync_now(trigger);
        std::mem::take(&mut *self.reports.lock_ignoring_poison())
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.mirror.close();
        let _ = crate::copy::remove(self.root.parent().unwrap());
    }
}

fn synced(reports: &[Report]) -> Option<(usize, bool)> {
    reports.iter().find_map(|report| match report {
        Report::Synced { files, rescan } => Some((files.len(), *rescan)),
        _ => None,
    })
}

#[test]
fn the_first_copy_takes_the_project_but_no_secrets_and_follows_changes_there() {
    let bench = Bench::new("mirror-first");
    bench.write("src/a.rs", "fn a() {}\n");
    bench.write("run.sh", "#!/bin/sh\n");
    std::fs::set_permissions(bench.server.join("run.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    bench.write(".env", "SECRET=1\n");
    bench.write(".gitignore", "node_modules\n*.log\n");
    bench.write("debug.log", "x\n");
    bench.write("node_modules/x/index.js", "x\n");
    bench.write("node_modules/x/package.json", "{}\n");
    bench.write("node_modules/@types/y/index.d.ts", "export {};\n");
    std::os::unix::fs::symlink("src/a.rs", bench.server.join("inside")).unwrap();
    std::os::unix::fs::symlink("../../outside", bench.server.join("escape")).unwrap();
    let reports = bench.sync(Trigger::Connected);
    assert!(synced(&reports).is_some(), "{reports:?}");
    assert_eq!(bench.copy("src/a.rs").as_deref(), Some("fn a() {}\n"));
    assert_eq!(
        bench.copy("inside").as_deref(),
        Some("fn a() {}\n"),
        "a link inside stays a link"
    );
    assert!(
        std::fs::symlink_metadata(bench.root.join("escape")).is_err(),
        "a link outside is refused"
    );
    assert_eq!(bench.copy(".env"), None);
    assert_eq!(bench.copy("debug.log"), None);
    assert_eq!(bench.copy("node_modules/x/index.js"), None);
    assert!(bench.copy("node_modules/x/package.json").is_some());
    assert!(bench.copy("node_modules/@types/y/index.d.ts").is_some());
    let run = bench.root.join("run.sh");
    assert_eq!(std::fs::metadata(&run).unwrap().permissions().mode() & 0o777, 0o444);
    assert_eq!(bench.mirror.mode_there(&run).map(|mode| mode & 0o777), Some(0o755));

    bench.write("src/a.rs", "fn a() { changed() }\n");
    bench.write("src/b.rs", "fn b() {}\n");
    std::fs::remove_file(bench.server.join("run.sh")).unwrap();
    let reports = bench.sync(Trigger::Focus);
    assert_eq!(synced(&reports), Some((3, false)), "{reports:?}");
    assert_eq!(bench.copy("src/a.rs").as_deref(), Some("fn a() { changed() }\n"));
    assert!(bench.copy("src/b.rs").is_some());
    assert!(!run.exists());
    assert!(
        bench.sync(Trigger::CommandEnd).is_empty(),
        "nothing changed, nothing reported"
    );
}

#[test]
fn git_lists_what_it_does_not_ignore_once_it_may_run_there() {
    let bench = Bench::new("mirror-git");
    bench.write("src/a.rs", "fn a() {}\n");
    bench.write(".gitignore", "target/\n");
    bench.write("target/debug/big", "x\n");
    let git = |args: &[&str]| {
        let status = std::process::Command::new("git")
            .args(args)
            .current_dir(&bench.server)
            .output()
            .unwrap()
            .status;
        assert!(status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "src/a.rs"]);
    bench.write("untracked.rs", "x\n");
    bench.mirror.set_listing(Listing::Git);
    bench.sync(Trigger::Connected);
    assert!(bench.copy("src/a.rs").is_some());
    assert!(bench.copy("untracked.rs").is_some(), "untracked files come too (-co)");
    assert_eq!(bench.copy("target/debug/big"), None);
    assert_eq!(bench.copy(".git/HEAD"), None, "the copy has no .git (E212)");
}

#[test]
fn names_this_mac_cannot_tell_apart_are_reported_and_never_taken() {
    let file = Stat {
        inode: 1,
        ctime: 1,
        ctime_ns: 0,
        size: 1,
        mode: 0o100_644,
    };
    let listed = Listed {
        complete: true,
        entries: ["README.md", "readme.md", "Docs/a.md", "docs/b.md", "src/ok.rs"]
            .iter()
            .map(|path| (path.to_string(), file))
            .collect(),
        ..Listed::default()
    };
    let (taken, reports) = chosen(&listed, &Budget::default(), |_| false, &BTreeSet::new());
    assert_eq!(taken.keys().collect::<Vec<_>>(), ["src/ok.rs"]);
    let Some(Report::Collisions(names)) = reports.first() else {
        panic!("{reports:?}");
    };
    assert_eq!(names.len(), 4);
}

#[test]
fn a_listing_that_breaks_off_changes_nothing() {
    let bench = Bench::new("mirror-broken");
    bench.write("a.rs", "a\n");
    bench.sync(Trigger::Connected);
    assert!(bench.copy("a.rs").is_some());
    std::fs::remove_file(bench.server.join("a.rs")).unwrap();
    bench.mirror.set_listing(Listing::Git);
    let reports = bench.sync(Trigger::Focus);
    assert!(
        matches!(reports.as_slice(), [Report::Failed(_)]),
        "Git fails outside a repository: {reports:?}"
    );
    assert!(
        bench.copy("a.rs").is_some(),
        "nothing is deleted after a failed listing"
    );
    bench.mirror.set_listing(Listing::Find);
    bench.mirror.close();
    *bench.local.shell.lock_ignoring_poison() = Some("/bin/sh | head -c 600".into());
    let reports = bench.sync(Trigger::Connected);
    assert!(
        matches!(reports.as_slice(), [Report::Failed(_)]),
        "output cut off: {reports:?}"
    );
    assert!(bench.copy("a.rs").is_some());
}

#[test]
fn an_empty_listing_or_a_mass_deletion_waits() {
    let bench = Bench::new("mirror-mass");
    for n in 0..300 {
        bench.write(&format!("f/{n}.txt"), "x");
    }
    bench.sync(Trigger::Connected);
    assert_eq!(bench.mirror.len(), 300);
    for n in 0..200 {
        std::fs::remove_file(bench.server.join(format!("f/{n}.txt"))).unwrap();
    }
    let reports = bench.sync(Trigger::Focus);
    assert!(reports.contains(&Report::Held(Hold::Deletions(200))), "{reports:?}");
    assert_eq!(bench.mirror.len(), 300);
    bench.mirror.allow_deletions();
    bench.mirror.wait();
    assert_eq!(bench.mirror.len(), 100);
    let deleted = std::mem::take(&mut *bench.reports.lock_ignoring_poison());
    assert_eq!(synced(&deleted), Some((200, false)), "{deleted:?}");
    std::fs::remove_dir_all(bench.server.join("f")).unwrap();
    let reports = bench.sync(Trigger::Focus);
    assert_eq!(reports, [Report::Held(Hold::Empty)]);
    assert_eq!(bench.mirror.len(), 100);
}

#[test]
fn more_changed_files_than_a_watcher_reports_ask_for_a_rescan() {
    let bench = Bench::new("mirror-rescan");
    for n in 0..10_001 {
        bench.write(&format!("d{}/{n}.txt", n % 50), "x");
    }
    let started = std::time::Instant::now();
    let reports = bench.sync(Trigger::Connected);
    assert_eq!(synced(&reports), Some((10_001, true)), "{reports:?}");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(60),
        "Stufe 0's limit"
    );
    for n in 0..10_001 {
        bench.write(&format!("d{}/{n}.txt", n % 50), "changed");
    }
    let reports = bench.sync(Trigger::Focus);
    assert_eq!(synced(&reports), Some((10_001, true)), "{reports:?}");
    assert_eq!(bench.copy("d7/9957.txt").as_deref(), Some("changed"));
    assert!(bench.sync(Trigger::Focus).is_empty());
}

#[test]
#[ignore = "a timing budget (E25), run by make perf on an idle Mac"]
fn budget_a_round_without_changes_in_ten_thousand_files_is_quick() {
    let bench = Bench::new("mirror-quiet-round");
    for n in 0..10_001 {
        bench.write(&format!("d{}/{n}.txt", n % 50), "x");
    }
    assert_eq!(synced(&bench.sync(Trigger::Connected)), Some((10_001, true)));
    let started = std::time::Instant::now();
    assert!(bench.sync(Trigger::Focus).is_empty());
    let took = started.elapsed();
    ide_core::perf::durations("ide-mirror: a round without changes in 10 001 files", &[took]);
    assert!(took < std::time::Duration::from_secs(5), "{took:?}");
}

#[test]
fn another_server_or_folder_asks_before_the_copy_follows() {
    let bench = Bench::new("mirror-identity");
    bench.write("a.rs", "a\n");
    bench.sync(Trigger::Connected);
    *bench.local.host.lock_ignoring_poison() = "me@elsewhere:22".into();
    bench.write("b.rs", "b\n");
    let reports = bench.sync(Trigger::Connected);
    let [Report::IdentityChanged { was, now }] = reports.as_slice() else {
        panic!("{reports:?}");
    };
    assert_eq!(
        (was.host.as_str(), now.host.as_str()),
        ("me@localhost:22", "me@elsewhere:22")
    );
    assert!(bench.copy("b.rs").is_none(), "nothing happens until the user answers");
    assert!(bench.sync(Trigger::Focus).is_empty());
    bench.mirror.accept_identity(now);
    bench.mirror.wait();
    assert!(bench.copy("b.rs").is_some());
}

#[test]
fn back_at_its_own_server_the_copy_goes_on_without_an_answer() {
    let bench = Bench::new("mirror-identity-back");
    bench.write("a.rs", "a\n");
    bench.sync(Trigger::Connected);
    let elsewhere = |host: &str| *bench.local.host.lock_ignoring_poison() = host.into();
    elsewhere("me@elsewhere:22");
    bench.sync(Trigger::Connected);
    bench.mirror.decline_identity();
    bench.write("b.rs", "b\n");
    elsewhere("me@localhost:22");
    bench.sync(Trigger::Connected);
    assert!(bench.copy("b.rs").is_some());
    elsewhere("me@elsewhere:22");
    let reports = bench.sync(Trigger::Connected);
    assert!(
        matches!(reports.as_slice(), [Report::IdentityChanged { .. }]),
        "it asks again: {reports:?}"
    );
}

#[test]
fn a_yes_to_running_programs_does_not_reach_the_server_that_took_the_old_ones_place() {
    let bench = Bench::new("mirror-yes-elsewhere");
    bench.write("a.rs", "a\n");
    bench.sync(Trigger::Connected);
    bench.mirror.close();
    bench.mirror.allow_running();
    *bench.local.host.lock_ignoring_poison() = "me@elsewhere:22".into();
    let reports = bench.sync(Trigger::Connected);
    let Some(Report::IdentityChanged { now, .. }) = reports.last() else {
        panic!("{reports:?}");
    };
    assert_ne!(bench.mirror.runs_there(), Some(true));
    bench.mirror.accept_identity(now);
    bench.mirror.wait();
    assert_eq!(bench.mirror.runs_there(), Some(false));
}

#[test]
fn gits_index_lock_holds_the_round_back_and_is_told() {
    let bench = Bench::new("mirror-lock");
    bench.write("a.rs", "a\n");
    bench.write(".git/index.lock", "");
    let reports = bench.sync(Trigger::Connected);
    let locked = Report::Held(Hold::Locked);
    assert_eq!(reports.last(), Some(&locked), "{reports:?}");
    assert!(bench.copy("a.rs").is_none());
    assert!(bench.sync(Trigger::Focus).is_empty(), "it is told once");
    std::fs::remove_file(bench.server.join(".git/index.lock")).unwrap();
    bench.sync(Trigger::Git);
    assert!(bench.copy("a.rs").is_some());
    bench.write(".git/index.lock", "");
    assert_eq!(bench.sync(Trigger::Focus), [locked], "another lock is news");
}

#[test]
fn a_change_to_the_copy_by_someone_else_is_set_right_from_the_server() {
    let bench = Bench::new("mirror-outside");
    bench.write("a.rs", "server\n");
    bench.sync(Trigger::Connected);
    let file = bench.root.join("a.rs");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    std::fs::write(&file, "changed here\n").unwrap();
    bench.mirror.changed_here(std::slice::from_ref(&file));
    bench.mirror.wait();
    assert_eq!(bench.copy("a.rs").as_deref(), Some("server\n"));
    let before = std::fs::metadata(&file).unwrap().modified().unwrap();
    bench.mirror.changed_here(std::slice::from_ref(&file));
    bench.mirror.wait();
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        before,
        "its own write is no change"
    );
}

#[test]
fn a_file_left_out_comes_one_by_one_on_request_and_stays() {
    let bench = Bench::new("mirror-asked");
    bench.write(".env", "KEY=1\n");
    bench.write("a.rs", "a\n");
    bench.sync(Trigger::Connected);
    assert!(bench.copy(".env").is_none());
    bench.mirror.fetch(&bench.root.join(".env")).unwrap();
    assert_eq!(bench.copy(".env").as_deref(), Some("KEY=1\n"));
    bench.write(".env", "KEY=2\n");
    bench.sync(Trigger::Focus);
    assert_eq!(bench.copy(".env").as_deref(), Some("KEY=2\n"));
    assert!(bench.mirror.fetch(&bench.root.join("missing")).is_err());
}

#[test]
fn nothing_of_the_project_starts_on_this_mac() {
    let bench = Bench::new("mirror-sentinel");
    let sentinel = bench.server.parent().unwrap().join("sentinel");
    let run = format!("#!/bin/sh\ntouch '{}'\n", sentinel.display());
    bench.write("build.sh", &run);
    std::fs::set_permissions(bench.server.join("build.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    bench.write(".git/config", "[core]\n\tfsmonitor = ./build.sh\n");
    bench.write(".git/hooks/post-checkout", &run);
    bench.write(".envrc", &run);
    bench.write(".cargo/config.toml", "[build]\nrustc-wrapper = \"./build.sh\"\n");
    bench.sync(Trigger::Connected);
    bench.sync(Trigger::Focus);
    assert!(bench.copy("build.sh").is_some());
    assert!(
        !sentinel.exists(),
        "neither the listing nor the copy ran the project's programs"
    );
    assert!(!bench.root.join(".git").exists() && !bench.root.join(".cargo").exists());
    assert!(bench.copy(".envrc").is_none());
    let mode = std::fs::metadata(bench.root.join("build.sh"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0, "no file of the copy is executable");
    let supervisor = ide_process::Supervisor::new();
    supervisor.fence(&bench.root, &[]);
    let mut command = std::process::Command::new("/bin/sh");
    command.arg("build.sh").current_dir(&bench.root);
    let refused = supervisor.spawn(command, ide_process::Kind::Tool, "build.sh");
    assert_eq!(
        refused.err().map(|e| e.kind()),
        Some(std::io::ErrorKind::PermissionDenied)
    );
    assert!(!sentinel.exists());
}

#[test]
fn links_that_lead_out_together_are_refused_in_any_order_and_over_a_folder() {
    let stat = |mode| Stat {
        inode: 1,
        ctime: 1,
        ctime_ns: 0,
        size: 1,
        mode,
    };
    let wanted: BTreeMap<String, Stat> = [
        ("x/y/d", stat(0o120_777)),
        ("x/y/l", stat(0o120_777)),
        ("x/y/d/in.txt", stat(0o100_644)),
        ("x/y/hard", stat(0o100_644)),
    ]
    .into_iter()
    .map(|(path, stat)| (path.to_string(), stat))
    .collect();
    let folder: (&str, u8, &[u8], &str) = ("./x/y/d/in.txt", b'0', b"in", "");
    let up: (&str, u8, &[u8], &str) = ("./x/y/d", b'2', b"", "../..");
    let out: (&str, u8, &[u8], &str) = ("./x/y/l", b'2', b"", "d/../../secret");
    let hard: (&str, u8, &[u8], &str) = ("./x/y/hard", b'1', b"", "./x/y/d");
    let orders = [
        vec![vec![up, out, hard]],
        vec![vec![out, up, hard]],
        vec![vec![up], vec![out]],
        vec![vec![out], vec![up]],
        vec![vec![folder, out], vec![up]],
    ];
    for (n, batches) in orders.iter().enumerate() {
        let dir = ide_core::testing::scratch(&format!("mirror-links-{n}"));
        std::fs::write(dir.join("secret"), "of this Mac").unwrap();
        let root = dir.join("copy");
        prepare(&root).unwrap();
        for batch in batches {
            let mut round = Round::new(&root, &dir.join("staging")).unwrap();
            unpack(&mut round, &archive(batch), &wanted, &BTreeSet::new());
        }
        let target = std::fs::read_link(root.join("x/y/d")).unwrap();
        assert_eq!(target, Path::new("../.."), "order {n}: a link to the root is fine");
        for path in ["x/y/l", "x/y/hard"] {
            let found = std::fs::symlink_metadata(root.join(path));
            assert!(found.is_err(), "order {n}: {path}");
        }
        crate::copy::remove(&root).unwrap();
    }
}

#[test]
fn a_link_an_earlier_version_let_in_goes_with_the_next_round() {
    let bench = Bench::new("mirror-link-legacy");
    bench.write("a.rs", "a\n");
    bench.write("d/b.rs", "b\n");
    std::os::unix::fs::symlink("d/../a.rs", bench.server.join("l")).unwrap();
    bench.sync(Trigger::Connected);
    let link = bench.root.join("l");
    assert!(std::fs::symlink_metadata(&link).is_err());
    let here = {
        let mut round = Round::new(&bench.root, &bench.root.with_file_name("staging")).unwrap();
        round.link("l", "d/../a.rs").unwrap()
    };
    let there = Stat {
        inode: 1,
        ctime: 1,
        ctime_ns: 0,
        size: 9,
        mode: 0o120_777,
    };
    let kept = Kept { there, here };
    let files = &bench.mirror.inner.manifest;
    files.lock_ignoring_poison().files.insert("l".into(), kept);
    bench.sync(Trigger::Focus);
    assert!(std::fs::symlink_metadata(&link).is_err());
    assert!(!bench.mirror.holds(&link));
    assert!(bench.copy("a.rs").is_some() && bench.copy("d/b.rs").is_some());
}

#[test]
fn a_round_that_panics_is_reported_and_the_next_one_runs() {
    let dir = ide_core::testing::scratch("mirror-panic");
    let server = dir.join("server");
    std::fs::create_dir_all(&server).unwrap();
    std::fs::write(server.join("a.rs"), "a\n").unwrap();
    let root = dir.join("workspace").join("copy");
    prepare(&root).unwrap();
    let reports = Arc::new(Mutex::new(Vec::new()));
    let heard = reports.clone();
    let panicked = AtomicBool::new(false);
    let mirror = Mirror::new(
        root.clone(),
        server.to_string_lossy().into_owned(),
        Arc::new(Local::new(&server)),
        move |report| {
            let synced = matches!(report, Report::Synced { .. });
            heard.lock_ignoring_poison().push(report);
            assert!(!synced || panicked.swap(true, Ordering::SeqCst), "the first copy");
        },
    );
    mirror.sync_now(Trigger::Connected);
    let failed = std::mem::take(&mut *reports.lock_ignoring_poison());
    assert!(
        matches!(failed.last(), Some(Report::Failed(why)) if why.contains("the first copy")),
        "{failed:?}"
    );
    std::fs::write(server.join("b.rs"), "b\n").unwrap();
    mirror.sync_now(Trigger::Focus);
    assert!(root.join("b.rs").exists(), "the copy goes on");
    mirror.close();
    crate::copy::remove(root.parent().unwrap()).unwrap();
}

#[test]
fn a_malicious_archive_writes_nothing_outside_and_nothing_unasked() {
    let dir = ide_core::testing::scratch("mirror-malicious");
    let root = dir.join("w/copy");
    prepare(&root).unwrap();
    let file = |mode| Stat {
        inode: 1,
        ctime: 1,
        ctime_ns: 0,
        size: 1,
        mode,
    };
    let wanted: BTreeMap<String, Stat> = [
        ("ok.txt", file(0o100_644)),
        ("up", file(0o120_777)),
        ("abs", file(0o120_777)),
        ("in", file(0o120_777)),
        ("in/evil.txt", file(0o100_644)),
        ("dev", file(0o100_644)),
        ("fifo", file(0o100_644)),
        ("hard", file(0o100_644)),
        ("typed", file(0o120_777)),
    ]
    .iter()
    .map(|(path, stat)| (path.to_string(), *stat))
    .collect();
    let bytes = archive(&[
        ("./ok.txt", b'0', b"ok", ""),
        ("/etc/evil", b'0', b"x", ""),
        ("../evil", b'0', b"x", ""),
        ("a/../../evil", b'0', b"x", ""),
        ("./unasked.txt", b'0', b"x", ""),
        ("./up", b'2', b"", "../.."),
        ("./abs", b'2', b"", "/etc"),
        ("./in", b'2', b"", "sub"),
        ("./in/evil.txt", b'0', b"x", ""),
        ("./dev", b'3', b"", ""),
        ("./fifo", b'6', b"", ""),
        ("./hard", b'1', b"", "/etc/passwd"),
        ("./typed", b'0', b"not a link", ""),
    ]);
    let unpacked = {
        let mut round = Round::new(&root, &dir.join("w/staging")).unwrap();
        unpack(&mut round, &bytes, &wanted, &BTreeSet::new())
    };
    let kept: Vec<&str> = unpacked.kept.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(kept, ["ok.txt", "in"]);
    assert_eq!(unpacked.refused.len(), 11, "{:?}", unpacked.refused);
    let mut found = Vec::new();
    for entry in ignore::WalkBuilder::new(&dir).hidden(false).build().flatten() {
        found.push(entry.path().strip_prefix(&dir).unwrap().to_path_buf());
    }
    found.sort();
    let expected: Vec<PathBuf> = ["", "w", "w/copy", "w/copy/in", "w/copy/ok.txt"]
        .iter()
        .map(PathBuf::from)
        .collect();
    assert_eq!(found, expected);
    assert!(!Path::new("/etc/evil").exists());
    crate::copy::remove(&dir.join("w")).unwrap();
}

/// A server whose archives note each time it packs one.
fn counting_archives(bench: &Bench, dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = std::env::var("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|folder| folder.join("tar"))
        .find(|tar| tar.is_file())
        .unwrap();
    let packed = dir.join("packed");
    std::fs::write(&packed, "").unwrap();
    ide_core::testing::script(
        dir,
        "tar",
        &format!(
            "#!/bin/sh\necho x >>'{}'\nexec {} \"$@\"",
            packed.display(),
            real.display()
        ),
    );
    *bench.local.env.lock_ignoring_poison() = vec![("PATH".into(), format!("{}:{path}", dir.display()))];
    packed
}

#[test]
fn a_link_that_leads_out_is_fetched_once_until_it_changes_and_takes_the_file_before_it_along() {
    let bench = Bench::new("mirror-absolute-link");
    let packed = counting_archives(&bench, &bench._dir.join("bin"));
    let archives = || std::fs::read_to_string(&packed).unwrap().lines().count();
    bench.write("l", "a file\n");
    bench.sync(Trigger::Connected);
    assert_eq!(bench.copy("l").as_deref(), Some("a file\n"));
    std::fs::remove_file(bench.server.join("l")).unwrap();
    std::os::unix::fs::symlink("/etc/hosts", bench.server.join("l")).unwrap();
    let before = archives();
    bench.sync(Trigger::Focus);
    assert_eq!(archives(), before + 1);
    assert!(
        std::fs::symlink_metadata(bench.root.join("l")).is_err(),
        "the file is gone there"
    );
    assert!(!bench.mirror.holds(&bench.root.join("l")));
    bench.sync(Trigger::Focus);
    assert_eq!(archives(), before + 1, "the refusal holds");

    bench.write("target", "t\n");
    std::fs::remove_file(bench.server.join("l")).unwrap();
    std::os::unix::fs::symlink("target", bench.server.join("l")).unwrap();
    bench.sync(Trigger::Focus);
    assert_eq!(
        bench.copy("l").as_deref(),
        Some("t\n"),
        "a changed link is looked at again"
    );
}

#[test]
fn a_copy_that_broke_off_after_its_first_archive_still_deletes_what_goes_there() {
    let bench = Bench::new("mirror-broken-off");
    for n in 0..=super::BATCH_FILES {
        bench.write(&format!("f/{n:05}.txt"), "x");
    }
    let bin = bench._dir.join("bin");
    let packed = counting_archives(&bench, &bin);
    let tar = std::fs::read_to_string(bin.join("tar")).unwrap();
    let manifest = bench.root.with_file_name("copy.json");
    let kept = bench._dir.join("then.json");
    let keep = format!(
        "#!/bin/sh\n[ $(wc -l <'{}') -eq 1 ]&&cp '{}' '{}'",
        packed.display(),
        manifest.display(),
        kept.display()
    );
    ide_core::testing::script(&bin, "tar", &tar.replacen("#!/bin/sh", &keep, 1));
    bench.sync(Trigger::Connected);
    bench.mirror.close();

    std::fs::copy(&kept, &manifest).unwrap();
    std::fs::remove_file(bench.server.join("f/00000.txt")).unwrap();
    assert!(bench.copy("f/00000.txt").is_some());
    let next = Mirror::new(
        bench.root.clone(),
        bench.server.to_string_lossy().into_owned(),
        bench.local.clone(),
        |_| {},
    );
    next.sync_now(Trigger::Connected);
    next.close();
    assert!(bench.copy("f/00000.txt").is_none(), "nothing there has it any more");
    assert_eq!(next.len(), super::BATCH_FILES);
}

#[test]
fn a_second_mass_deletion_of_as_many_files_asks_again() {
    let bench = Bench::new("mirror-mass-again");
    let write = |range: std::ops::Range<usize>| range.for_each(|n| bench.write(&format!("f/{n}.txt"), "x"));
    let remove = || {
        for n in 0..200 {
            std::fs::remove_file(bench.server.join(format!("f/{n}.txt"))).unwrap();
        }
    };
    write(0..300);
    bench.sync(Trigger::Connected);
    remove();
    assert!(bench.sync(Trigger::Focus).contains(&Report::Held(Hold::Deletions(200))));
    bench.mirror.allow_deletions();
    bench.mirror.wait();
    assert_eq!(bench.mirror.len(), 100);
    bench.reports.lock_ignoring_poison().clear();

    write(0..200);
    bench.sync(Trigger::Focus);
    assert_eq!(bench.mirror.len(), 300);
    remove();
    let reports = bench.sync(Trigger::Focus);
    assert!(reports.contains(&Report::Held(Hold::Deletions(200))), "{reports:?}");
}

#[test]
fn a_listing_whose_stat_breaks_off_deletes_nothing() {
    let bench = Bench::new("mirror-stat-cut");
    let names = ["a.rs", "b.rs", "c.rs"];
    for name in names {
        bench.write(name, "x");
    }
    bench.sync(Trigger::Connected);
    let (bin, full) = (bench.server.with_file_name("bin"), bench.server.with_file_name("full"));
    std::fs::create_dir_all(&bin).unwrap();
    let path = std::env::var("PATH").unwrap_or_default();
    let real = std::env::split_paths(&path).map(|folder| folder.join("stat"));
    let real = real.into_iter().find(|file| file.is_file()).unwrap();
    let wrapper = format!(
        "#!/bin/sh\n[ -e '{}' ]||exec {real} \"$@\"\n{real} \"$@\"|head -n 1\n\
         echo 'stat: write error: No space left on device' >&2;exit 1\n",
        full.display(),
        real = real.display(),
    );
    ide_core::testing::script(&bin, "stat", &wrapper);
    for channel in [&bench.mirror.inner.short, &bench.mirror.inner.long] {
        channel.close();
        channel.keep_path(&format!("{}:{path}", bin.display()));
    }
    std::fs::remove_file(bench.server.join("a.rs")).unwrap();
    std::fs::write(&full, "").unwrap();
    bench.sync(Trigger::Focus);
    assert!(names.iter().all(|name| bench.copy(name).is_some()));
    std::fs::remove_file(&full).unwrap();
    bench.sync(Trigger::Focus);
    assert_eq!(names.map(|name| bench.copy(name).is_some()), [false, true, true]);
}
