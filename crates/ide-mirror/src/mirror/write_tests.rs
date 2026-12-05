use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;

use super::{WriteError, checksum};
use crate::copy::prepare;
use crate::testing::{Faults, Local};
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
    bench.mirror.inner.control.lock_ignoring_poison().paused = true;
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
