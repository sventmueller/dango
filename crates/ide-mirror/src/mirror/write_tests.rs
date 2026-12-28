use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;

use super::{WriteError, checksum};
use crate::copy::prepare;
use crate::testing::{Faults, Local, Losses, Lost};
use crate::{Mirror, Report, Trigger};

/// A server folder of this Mac with `/bin/sh` as its shell, and the copy of it.
struct Bench {
    dir: ide_core::testing::Scratch,
    server: PathBuf,
    root: PathBuf,
    local: Arc<Local>,
    mirror: Mirror,
    reports: Arc<Mutex<Vec<Report>>>,
}

impl Bench {
    fn new(name: &str, files: &[(&str, &str)]) -> Bench {
        let dir = ide_core::testing::scratch(name);
        let server = dir.join("server");
        for (path, text) in files {
            let path = server.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        std::fs::create_dir_all(&server).unwrap();
        let root = dir.join("workspace").join("copy");
        prepare(&root).unwrap();
        let local = Arc::new(Local::new(&server));
        let reports = Arc::new(Mutex::new(Vec::new()));
        let heard = reports.clone();
        let mirror = Mirror::new(
            root.clone(),
            server.to_string_lossy().into_owned(),
            local.clone(),
            move |report| heard.lock_ignoring_poison().push(report),
        );
        mirror.sync_now(Trigger::Connected);
        Bench {
            server: server.canonicalize().unwrap(),
            root,
            local,
            mirror,
            reports,
            dir,
        }
    }

    fn there(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.server.join(path)).ok()
    }

    fn here(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.root.join(path)).ok()
    }

    fn copy(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    /// What the rounds the changes started reported, once they are done.
    fn settled(&self) -> Vec<Report> {
        self.mirror.wait();
        std::mem::take(&mut *self.reports.lock_ignoring_poison())
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.mirror.close();
        let _ = crate::copy::remove(self.root.parent().unwrap());
    }
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_write_replaces_the_file_there_with_its_mode_and_the_copy_follows_without_a_new_fetch() {
    let bench = Bench::new("write-replace", &[("src/a.rs", "old\n")]);
    std::fs::set_permissions(bench.server.join("src/a.rs"), std::fs::Permissions::from_mode(0o750)).unwrap();
    bench.settled();
    let file = bench.copy("src/a.rs");
    bench.mirror.write(&file, b"new\n", Some(&checksum(b"old\n"))).unwrap();
    assert_eq!(bench.there("src/a.rs").as_deref(), Some("new\n"));
    assert_eq!(bench.here("src/a.rs").as_deref(), Some("new\n"));
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&bench.server.join("src/a.rs")), 0o750, "the mode there stays");
    assert_eq!(mode(&file), 0o444, "the copy stays read-only");
    assert_eq!(names_in(&bench.server.join("src")), ["a.rs"], "no temporary file stays");
    let reports = bench.settled();
    assert!(
        !reports.iter().any(|report| matches!(report, Report::Synced { .. })),
        "the round after the save fetches nothing: {reports:?}"
    );
}

/// Has the server's `tar` pack first, then say so with a line in the first pipe and send nothing before one comes in the
/// second, so a test acts while an archive with the older content is on its way. The test holds both open for reading
/// and writing, as macOS may lose the end of a pipe that is closed as soon as it opened.
fn hold_archives(bench: &Bench, dir: &Path) -> [std::fs::File; 2] {
    std::fs::create_dir_all(dir).unwrap();
    let path = std::env::var("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|folder| folder.join("tar"))
        .find(|tar| tar.is_file())
        .unwrap();
    let wrapper = format!(
        "#!/bin/sh\n{} \"$@\" >\"$HOLD/archive\"\necho >\"$HOLD/packed\"\nread _ <\"$HOLD/go\"\ncat \"$HOLD/archive\"",
        real.display()
    );
    ide_core::testing::script(dir, "tar", &wrapper);
    let pipes = ["packed", "go"].map(|name| {
        let pipe = dir.join(name);
        ide_core::testing::named_pipe(&pipe);
        let both = std::fs::OpenOptions::new().read(true).write(true).open(pipe);
        both.unwrap()
    });
    let path = format!("{}:{path}", dir.display());
    // The first round kept the `PATH` it found, which the probe of a new connection starts from.
    bench.mirror.inner.short.keep_path(&path);
    bench.mirror.inner.long.keep_path(&path);
    *bench.local.env.lock_ignoring_poison() = vec![
        ("HOLD".into(), dir.to_string_lossy().into_owned()),
        ("PATH".into(), path),
    ];
    pipes
}

#[test]
fn a_save_during_a_copy_neither_waits_for_the_line_nor_is_undone_by_what_it_brings() {
    let bench = Bench::new("write-during-copy", &[]);
    bench.mirror.close();
    let hold = bench.dir.join("hold");
    let [mut packed, mut go] = hold_archives(&bench, &hold);
    for name in ["saved.txt", "deleted.txt", "old/moved.txt", "other.txt"] {
        let path = bench.server.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "older\n").unwrap();
    }
    bench.mirror.sync(Trigger::Connected);
    std::io::Read::read_exact(&mut packed, &mut [0]).unwrap();
    // The round that runs is the last, so nothing sets its mistakes right.
    bench.mirror.inner.control().held = true;
    let (done, saved) = std::sync::mpsc::channel();
    let (mirror, root) = (bench.mirror.clone(), bench.root.clone());
    let saving = std::thread::spawn(move || {
        mirror.write(&root.join("saved.txt"), b"mine\n", None).unwrap();
        mirror.delete(&root.join("deleted.txt")).unwrap();
        mirror.rename(&root.join("old"), &root.join("new")).unwrap();
        done.send(()).unwrap();
    });
    let in_time = saved.recv_timeout(std::time::Duration::from_secs(20));
    let during = bench.here("saved.txt");
    std::io::Write::write_all(&mut go, b"\n").unwrap();
    saving.join().unwrap();
    bench.mirror.wait();
    assert!(in_time.is_ok(), "the save waited for the archive");
    assert_eq!(during.as_deref(), Some("mine\n"));
    assert_eq!(bench.here("saved.txt").as_deref(), Some("mine\n"));
    assert_eq!(bench.here("deleted.txt"), None);
    assert_eq!(bench.here("old/moved.txt"), None);
    assert_eq!(bench.here("other.txt").as_deref(), Some("older\n"));
}

#[test]
fn a_link_that_would_lead_out_from_its_new_place_does_not_move_along() {
    let bench = Bench::new("write-move-link", &[("a.txt", "a\n"), ("x/y/b.txt", "b\n")]);
    std::os::unix::fs::symlink("../../a.txt", bench.server.join("x/y/l")).unwrap();
    bench.mirror.sync_now(Trigger::Focus);
    assert_eq!(bench.here("x/y/l").as_deref(), Some("a\n"));
    bench.mirror.inner.control().held = true;
    bench.mirror.rename(&bench.copy("x/y"), &bench.copy("z")).unwrap();
    assert_eq!(bench.here("z/b.txt").as_deref(), Some("b\n"));
    assert!(std::fs::symlink_metadata(bench.copy("z/l")).is_err());
    assert!(!bench.mirror.holds(&bench.copy("z/l")) && !bench.mirror.holds(&bench.copy("x/y/l")));
}

#[test]
fn a_file_changed_there_since_it_was_read_is_not_overwritten() {
    let bench = Bench::new("write-conflict", &[("a.txt", "read\n")]);
    std::fs::write(bench.server.join("a.txt"), "an agent's\n").unwrap();
    let written = bench
        .mirror
        .write(&bench.copy("a.txt"), b"mine\n", Some(&checksum(b"read\n")));
    assert!(matches!(written, Err(WriteError::Changed)), "{written:?}");
    assert_eq!(bench.there("a.txt").as_deref(), Some("an agent's\n"));
    assert_eq!(
        bench.here("a.txt").as_deref(),
        Some("an agent's\n"),
        "the copy fetches the change"
    );
    bench
        .mirror
        .write(&bench.copy("a.txt"), b"mine\n", None)
        .expect("overwriting writes whatever is there");
    assert_eq!(bench.there("a.txt").as_deref(), Some("mine\n"));
}

#[test]
fn a_write_whose_bytes_are_there_already_counts_as_done() {
    let bench = Bench::new("write-same", &[("a.txt", "done\n")]);
    assert_eq!(
        bench.mirror.checksum_there(&bench.copy("a.txt")).unwrap(),
        Some(checksum(b"done\n"))
    );
    assert_eq!(bench.mirror.checksum_there(&bench.copy("none.txt")).unwrap(), None);
    bench
        .mirror
        .write(
            &bench.copy("a.txt"),
            b"done\n",
            Some(&checksum(b"what the lost answer left\n")),
        )
        .expect("the same checksum there means the write is done");
}

#[test]
fn a_write_through_a_link_writes_its_target_and_keeps_the_link() {
    let bench = Bench::new("write-link", &[("src/a.rs", "old\n")]);
    std::os::unix::fs::symlink("src/a.rs", bench.server.join("inside")).unwrap();
    bench.mirror.sync_now(Trigger::Focus);
    bench.settled();
    bench
        .mirror
        .write(&bench.copy("inside"), b"new\n", Some(&checksum(b"old\n")))
        .unwrap();
    assert!(
        std::fs::symlink_metadata(bench.server.join("inside"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(bench.there("src/a.rs").as_deref(), Some("new\n"));
    assert_eq!(bench.here("src/a.rs").as_deref(), Some("new\n"));
    assert_eq!(bench.here("inside").as_deref(), Some("new\n"));
}

#[test]
fn an_abort_at_any_step_leaves_the_old_content_or_the_new_and_a_second_write_finishes() {
    let bench = Bench::new("write-abort", &[("a.txt", "old\n")]);
    let faults = Faults::install(&bench.local, &bench.dir.join("faults"));
    // The shells open anew with the steps counted, and no round runs beside the writes to count steps of its own.
    bench.mirror.inner.short.close();
    bench.mirror.inner.long.close();
    for channel in [&bench.mirror.inner.short, &bench.mirror.inner.long] {
        channel.keep_path(&faults.path());
    }
    bench.mirror.inner.control().held = true;
    let file = bench.copy("a.txt");
    let (old, new) = (checksum(b"old\n"), checksum(b"new\n"));
    let mut step = 1;
    loop {
        std::fs::write(bench.server.join("a.txt"), "old\n").unwrap();
        faults.at(step);
        let written = bench.mirror.write(&file, b"new\n", Some(&old));
        let reached = faults.count();
        faults.at(0);
        let there = bench.there("a.txt");
        match &written {
            Ok(()) => assert_eq!(there.as_deref(), Some("new\n"), "step {step}"),
            Err(error) => assert_eq!(there.as_deref(), Some("old\n"), "step {step}: {error:?}"),
        }
        bench
            .mirror
            .write(&file, b"new\n", Some(&old))
            .unwrap_or_else(|error| panic!("step {step}: the second write fails: {error:?}"));
        assert_eq!(bench.there("a.txt").as_deref(), Some("new\n"), "step {step}");
        assert_eq!(
            names_in(&bench.server),
            ["a.txt"],
            "step {step}: no temporary file stays"
        );
        if reached < step {
            break;
        }
        step += 1;
        assert!(step < 400, "the write never ends without a fault");
    }
    assert!(step > 10, "only {step} steps were broken off");
    assert_eq!(checksum(bench.here("a.txt").unwrap().as_bytes()), new);
}

/// A bench without rounds whose server loses the answers a test plans.
fn losing(name: &str, files: &[(&str, &str)]) -> (Bench, Losses) {
    let bench = Bench::new(name, files);
    let losses = Losses::install(&bench.local, &bench.dir.join("losses"));
    bench.mirror.inner.short.close();
    bench.mirror.inner.long.close();
    bench.mirror.inner.control().held = true;
    (bench, losses)
}

/// The script of another who writes `text` as `path` of the server.
fn other(bench: &Bench, path: &str, text: &str) -> String {
    format!("printf %s '{text}' >'{}'", bench.server.join(path).display())
}

#[test]
fn a_change_whose_answer_alone_was_lost_counts_as_done() {
    let (bench, losses) = losing(
        "write-lost-after",
        &[("a.txt", "a\n"), ("dir/b.txt", "b\n"), ("c.txt", "c\n")],
    );
    let after = || Some((Lost::After, String::new()));
    losses.plan(&[after()]);
    bench.mirror.create(&bench.copy("new.txt"), Some(b"new\n")).unwrap();
    assert_eq!(bench.there("new.txt").as_deref(), Some("new\n"));
    assert_eq!(
        bench.here("new.txt").as_deref(),
        Some("new\n"),
        "the copy has it at once"
    );
    losses.plan(&[after()]);
    bench.mirror.create(&bench.copy("folder"), None).unwrap();
    assert!(bench.server.join("folder").is_dir());
    for (from, to) in [("a.txt", "moved.txt"), ("dir", "folder/dir")] {
        losses.plan(&[None, after()]);
        bench.mirror.rename(&bench.copy(from), &bench.copy(to)).unwrap();
        assert!(!bench.server.join(from).exists() && bench.server.join(to).exists());
    }
    assert_eq!(bench.here("folder/dir/b.txt").as_deref(), Some("b\n"));
    losses.plan(&[None, after()]);
    bench.mirror.delete(&bench.copy("c.txt")).unwrap();
    assert!(bench.there("c.txt").is_none() && bench.here("c.txt").is_none());
}

#[test]
fn a_change_that_never_arrived_is_no_success_where_another_took_the_name() {
    let (bench, losses) = losing("write-lost-before", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    let before = |script: String| Some((Lost::Before, script));
    losses.plan(&[before(other(&bench, "new.txt", "theirs"))]);
    let made = bench.mirror.create(&bench.copy("new.txt"), Some(b"mine\n"));
    assert_eq!(made.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(bench.there("new.txt").as_deref(), Some("theirs"));

    let folder = bench.server.join("folder");
    let theirs = format!("mkdir '{0}';printf x >'{0}/x'", folder.display());
    losses.plan(&[before(theirs)]);
    let made = bench.mirror.create(&bench.copy("folder"), None);
    assert_eq!(made.unwrap_err().kind(), io::ErrorKind::AlreadyExists);

    let moved_away = format!(
        "rm '{}';{}",
        bench.server.join("a.txt").display(),
        other(&bench, "to.txt", "theirs")
    );
    losses.plan(&[None, before(moved_away)]);
    let renamed = bench.mirror.rename(&bench.copy("a.txt"), &bench.copy("to.txt"));
    assert_eq!(renamed.unwrap_err().kind(), io::ErrorKind::NotFound);
    assert_eq!(bench.there("to.txt").as_deref(), Some("theirs"));
    assert_eq!(
        bench.here("to.txt"),
        None,
        "the copy does not take it for the moved file"
    );
}

#[test]
fn a_repeated_delete_spares_what_another_put_in_the_place() {
    let (bench, losses) = losing("write-lost-delete", &[("a.txt", "a\n")]);
    losses.plan(&[None, Some((Lost::After, other(&bench, "a.txt", "theirs")))]);
    assert!(bench.mirror.delete(&bench.copy("a.txt")).is_err());
    assert_eq!(bench.there("a.txt").as_deref(), Some("theirs"));
    bench.mirror.delete(&bench.copy("a.txt")).unwrap();
    assert!(bench.there("a.txt").is_none());
}

#[test]
fn files_and_folders_are_made_renamed_and_deleted_there_and_in_the_copy() {
    let bench = Bench::new("write-files", &[("src/a.rs", "a\n"), ("src/b.rs", "b\n")]);
    bench.settled();
    bench
        .mirror
        .create(&bench.copy("src/new.rs"), Some(b"fn n() {}\n"))
        .unwrap();
    assert_eq!(bench.there("src/new.rs").as_deref(), Some("fn n() {}\n"));
    assert_eq!(bench.here("src/new.rs").as_deref(), Some("fn n() {}\n"));
    assert!(bench.mirror.holds(&bench.copy("src/new.rs")) && !bench.mirror.holds(&bench.copy("src/none.rs")));
    let again = bench.mirror.create(&bench.copy("src/new.rs"), Some(b""));
    assert_eq!(again.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(
        bench.there("src/new.rs").as_deref(),
        Some("fn n() {}\n"),
        "creating never overwrites"
    );

    bench.mirror.create(&bench.copy("docs"), None).unwrap();
    assert!(bench.server.join("docs").is_dir() && bench.copy("docs").is_dir());

    bench
        .mirror
        .rename(&bench.copy("src/a.rs"), &bench.copy("src/c.rs"))
        .unwrap();
    assert_eq!(bench.there("src/c.rs").as_deref(), Some("a\n"));
    assert_eq!(bench.here("src/c.rs").as_deref(), Some("a\n"));
    assert!(bench.there("src/a.rs").is_none() && bench.here("src/a.rs").is_none());
    let taken = bench.mirror.rename(&bench.copy("src/b.rs"), &bench.copy("src/c.rs"));
    assert_eq!(taken.unwrap_err().kind(), io::ErrorKind::AlreadyExists);

    bench.mirror.rename(&bench.copy("src"), &bench.copy("lib")).unwrap();
    assert_eq!(bench.here("lib/b.rs").as_deref(), Some("b\n"));
    assert!(!bench.copy("src").exists());
    let mode = std::fs::metadata(bench.copy("lib")).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o555, "a moved folder of the copy stays read-only");

    bench.mirror.delete(&bench.copy("lib")).unwrap();
    assert!(!bench.server.join("lib").exists() && !bench.copy("lib").exists());
    bench
        .mirror
        .delete(&bench.copy("lib"))
        .expect("deleting what is gone is no error");
    let reports = bench.settled();
    assert!(
        !reports.iter().any(|report| matches!(report, Report::Failed(_))),
        "{reports:?}"
    );
    assert_eq!(bench.mirror.len(), 0, "{reports:?}");
}

#[test]
fn a_refresh_brings_the_copy_to_the_file_there_or_removes_it() {
    let bench = Bench::new("write-refresh", &[("a.txt", "one\n")]);
    std::fs::write(bench.server.join("a.txt"), "two!\n").unwrap();
    bench.mirror.refresh(&bench.copy("a.txt")).unwrap();
    assert_eq!(bench.here("a.txt").as_deref(), Some("two!\n"));
    std::fs::remove_file(bench.server.join("a.txt")).unwrap();
    bench.mirror.refresh(&bench.copy("a.txt")).unwrap();
    assert!(bench.here("a.txt").is_none());
}

#[test]
fn without_a_connection_a_change_fails_at_once() {
    let bench = Bench::new("write-closed", &[("a.txt", "x\n")]);
    bench.mirror.close();
    let started = std::time::Instant::now();
    let written = bench.mirror.write(&bench.copy("a.txt"), b"y\n", None);
    assert!(
        matches!(&written, Err(WriteError::Io(error)) if error.kind() == io::ErrorKind::NotConnected),
        "{written:?}"
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    assert_eq!(bench.there("a.txt").as_deref(), Some("x\n"));
    let outside = bench.mirror.write(Path::new("/etc/hosts"), b"", None);
    assert!(matches!(outside, Err(WriteError::Io(error)) if error.kind() == io::ErrorKind::InvalidInput));
}

#[test]
fn a_path_from_a_link_is_resolved_inside_the_folder_or_not_at_all() {
    assert_eq!(super::normalize("src/../lib/./a.rs").as_deref(), Some("lib/a.rs"));
    assert_eq!(super::normalize("../a"), None);
    assert!(super::below("src/a", "src") && super::below("src", "src") && !super::below("srcx", "src"));
}

#[test]
fn an_input_the_server_cannot_store_whole_replaces_nothing() {
    let bench = Bench::new("write-full-tmp", &[("a.txt", "read\n")]);
    let bin = bench.dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    // Stands for a full temporary folder: a large input arrives cut short and the decode fails.
    ide_core::testing::script(
        &bin,
        "base64",
        "#!/bin/sh\no=$(mktemp)\n/usr/bin/base64 \"$@\" >\"$o\";c=$?\n\
         if [ $(($(wc -c <\"$o\"))) -gt 50000 ];then head -c 50000 \"$o\";c=1;else cat \"$o\";fi\n\
         rm -f \"$o\";exit $c\n",
    );
    let path = std::env::var("PATH").unwrap_or_default();
    *bench.local.env.lock_ignoring_poison() = vec![("PATH".into(), format!("{}:{path}", bin.display()))];
    bench.mirror.inner.short.close();
    bench.mirror.inner.long.close();
    bench.mirror.inner.control().held = true;

    let large = vec![b'x'; 100_000];
    let written = bench
        .mirror
        .write(&bench.copy("a.txt"), &large, Some(&checksum(b"read\n")));
    assert!(written.is_err(), "a cut input counts as written");
    assert_eq!(bench.there("a.txt").as_deref(), Some("read\n"));

    assert!(bench.mirror.create(&bench.copy("new.txt"), Some(&large)).is_err());
    assert_eq!(bench.there("new.txt"), None);
}

#[test]
fn a_file_written_in_place_goes_back_where_the_write_breaks_off() {
    let bench = Bench::new("write-in-place-full", &[("a.txt", "read\n")]);
    std::fs::hard_link(bench.server.join("a.txt"), bench.server.join("b.txt")).unwrap();
    let bin = bench.dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    // Stands for a full volume of the project: only the start of the job's input fits.
    ide_core::testing::script(
        &bin,
        "cat",
        "#!/bin/sh\ncase $1 in */i) head -c 3 \"$1\";echo 'cat: No space left on device' >&2;exit 1;; esac\n\
         exec /bin/cat \"$@\"\n",
    );
    let path = std::env::var("PATH").unwrap_or_default();
    let path = format!("{}:{path}", bin.display());
    for channel in [&bench.mirror.inner.short, &bench.mirror.inner.long] {
        channel.close();
        channel.keep_path(&path);
    }
    bench.mirror.inner.control().held = true;
    let written = bench
        .mirror
        .write(&bench.copy("a.txt"), b"longer\n", Some(&checksum(b"read\n")));
    assert!(
        matches!(&written, Err(WriteError::Io(error)) if error.kind() == io::ErrorKind::StorageFull),
        "{written:?}"
    );
    assert_eq!(bench.there("a.txt").as_deref(), Some("read\n"));
}
