use std::ffi::OsString;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_document::{Checksum, New, Store, StoreError};
use ide_git::{Job, Server};

use super::{CurrentGit, Writes};
use crate::testing::Copy;

fn writes(copy: &Copy) -> Writes {
    Writes::new(Arc::new(Mutex::new(copy.mirror.clone())))
}

fn there(copy: &Copy, path: &str) -> Option<String> {
    std::fs::read_to_string(copy.server.join(path)).ok()
}

#[test]
fn saving_writes_the_file_there_unless_it_changed_since_it_was_read() {
    let copy = Copy::new("store-write", &[("a.txt", "one")]);
    let writes = writes(&copy);
    let a = copy.root.join("a.txt");
    assert!(writes.holds(&a), "the first round took the file");
    assert!(!writes.holds(&copy.root.join("b.txt")));
    writes.write(&a, b"two", Some(Checksum::of(b"one"))).unwrap();
    assert_eq!(there(&copy, "a.txt").as_deref(), Some("two"));
    let stale = writes.write(&a, b"three", Some(Checksum::of(b"one")));
    assert!(matches!(stale, Err(StoreError::Changed)), "{stale:?}");
    assert_eq!(there(&copy, "a.txt").as_deref(), Some("two"));
    writes.write(&a, b"four", None).unwrap();
    assert_eq!(there(&copy, "a.txt").as_deref(), Some("four"));
    let ran = writes.lane().ask_within(Duration::from_secs(10), || 7);
    assert!(ran.is_ok(), "the workspace's queue runs jobs");
}

#[test]
fn the_file_list_creates_renames_and_deletes_there() {
    let copy = Copy::new("store-files", &[("a.txt", "one")]);
    let writes = writes(&copy);
    writes.create(&copy.root.join("dir"), New::Folder).unwrap();
    assert!(copy.server.join("dir").is_dir());
    writes.create(&copy.root.join("dir/b.txt"), New::File(b"bee")).unwrap();
    assert_eq!(there(&copy, "dir/b.txt").as_deref(), Some("bee"));
    writes
        .rename(&copy.root.join("dir/b.txt"), &copy.root.join("c.txt"))
        .unwrap();
    assert_eq!(there(&copy, "dir/b.txt"), None);
    assert_eq!(there(&copy, "c.txt").as_deref(), Some("bee"));
    writes.delete(&copy.root.join("c.txt")).unwrap();
    assert_eq!(there(&copy, "c.txt"), None);
    // What is already gone there counts as deleted.
    assert!(writes.delete(&copy.root.join("missing.txt")).is_ok());
}

#[test]
fn a_closed_connection_is_said_in_words_and_other_errors_stay_as_they_are() {
    let copy = Copy::new("store-closed", &[("a.txt", "one")]);
    let writes = writes(&copy);
    assert!(
        writes
            .create(&std::path::PathBuf::from("/elsewhere/x"), New::Folder)
            .is_err()
    );
    copy.mirror.close();
    let Err(StoreError::Io(error)) = writes.write(&copy.root.join("a.txt"), b"two", None) else {
        panic!("a closed connection refuses the write");
    };
    assert_eq!(error.kind(), io::ErrorKind::NotConnected);
    assert!(error.to_string().contains("Keine Verbindung zum Server"), "{error}");
    for refused in [
        writes.create(&copy.root.join("b.txt"), New::File(b"b")),
        writes.rename(&copy.root.join("a.txt"), &copy.root.join("b.txt")),
        writes.delete(&copy.root.join("a.txt")),
    ] {
        let error = refused.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotConnected);
        assert!(error.to_string().contains("Keine Verbindung zum Server"), "{error}");
    }
    assert_eq!(there(&copy, "a.txt").as_deref(), Some("one"));
    let other = super::said(io::Error::new(io::ErrorKind::PermissionDenied, "denied"));
    assert_eq!(other.to_string(), "denied");
}

fn job<'a>(dir: &'a std::path::Path, args: &'a [OsString]) -> Job<'a> {
    Job {
        dir,
        program: "/bin/sh",
        args,
        env: &[],
        input: None,
        limit: Some(Duration::from_secs(20)),
        cancel: None,
        long: false,
        trace: false,
        forward_agent: false,
    }
}

#[test]
fn git_there_refuses_until_the_user_lets_the_workspace_run_programs_there() {
    let copy = Copy::new("store-git", &[("a.txt", "one")]);
    let git = CurrentGit(Arc::new(Mutex::new(copy.mirror.clone())));
    let server = copy.server.canonicalize().unwrap();
    let a = copy.root.join("a.txt");
    assert_eq!(git.there(&a), Some(server.join("a.txt")));
    assert_eq!(git.here(&server.join("a.txt")), Some(a.clone()));
    assert_eq!(git.there(std::path::Path::new("/elsewhere")), None);
    let args = [OsString::from("-c"), OsString::from("echo ran")];
    let refused = git.run(&job(&server, &args)).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
    // The server folder is no repository, which Git's listing needs.
    copy.mirror.set_listing(ide_mirror::Listing::Find);
    copy.mirror.allow_running();
    copy.mirror.wait();
    let ran = git.run(&job(&server, &args)).unwrap();
    assert_eq!((ran.code, String::from_utf8_lossy(&ran.stdout).trim()), (0, "ran"));
    std::fs::write(copy.server.join("b.txt"), "bee").unwrap();
    git.follow();
    assert!(
        copy.mirror.holds(&copy.root.join("b.txt")),
        "following takes the new file"
    );
    std::fs::write(copy.server.join("c.txt"), "sea").unwrap();
    git.changed();
    copy.mirror.wait();
    assert!(copy.mirror.holds(&copy.root.join("c.txt")), "a change starts a round");
}

#[test]
fn a_full_server_is_not_told_as_a_full_volume_of_this_mac() {
    use ide_core::explain::Explain;
    let full = super::said(io::Error::new(io::ErrorKind::StorageFull, "No space left on device"));
    assert_eq!(full.kind(), io::ErrorKind::StorageFull);
    assert_ne!(full.explain(), io::Error::from(io::ErrorKind::StorageFull).explain());
}
