use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_mirror::{Listing, Trigger};
use ide_remote::{State, Target};

use super::{Remote, changed, heard};
use crate::testing::{Bench, Copy, calls, set_quitting, windows_asked};
use crate::workspace::from_home;

#[test]
fn the_home_folder_there_reads_as_a_tilde() {
    let home = Some("/home/sven");
    assert_eq!(from_home("/home/sven", home), "~");
    assert_eq!(from_home("/home/sven/project", home), "~/project");
    assert_eq!(from_home("/home/svenja", home), "/home/svenja");
    assert_eq!(from_home("/var/log", home), "/var/log");
    assert_eq!(from_home("/var/log", None), "/var/log");
    assert_eq!(from_home("/etc", Some("/")), "/etc");
}

type Opened = Rc<RefCell<Vec<PathBuf>>>;

/// What `open` was given, kept for the test to look at.
fn opener() -> (Opened, impl Fn() -> Box<dyn FnOnce(PathBuf)>) {
    let opened = Rc::new(RefCell::new(Vec::new()));
    let keep = opened.clone();
    let open = move || -> Box<dyn FnOnce(PathBuf)> {
        let keep = keep.clone();
        Box::new(move |path| keep.borrow_mut().push(path))
    };
    (opened, open)
}

fn until(what: &str, done: impl Fn() -> bool) {
    ide_core::testing::eventually(Duration::from_secs(10), what, done);
}

#[test]
fn every_state_of_the_connection_shows_and_a_closed_one_ends_the_forwards() {
    let bench = Bench::new("remote-states", "box", "app");
    let remote = &bench.remote;
    let token = remote.token.clone();
    assert_eq!(remote.state(), State::Closed);
    changed(&token, State::Connecting);
    assert_eq!(
        (remote.state(), calls()),
        (State::Connecting, vec!["changed".to_string()])
    );
    remote.forwards.borrow_mut().push((80, 5080));
    changed(&token, State::Failed("refused".into()));
    assert_eq!(remote.state(), State::Failed("refused".into()));
    assert!(remote.forwards().is_empty(), "the forwards end with the connection");
    changed(&token, State::Disconnected("gone".into()));
    assert_eq!(remote.state(), State::Disconnected("gone".into()));
    changed("another", State::Closed);
    assert_eq!(
        remote.state(),
        State::Disconnected("gone".into()),
        "another workspace's state"
    );
    changed(&token, State::Connected);
    assert_eq!(remote.state(), State::Connected);
    changed(&token, State::Closed);
    assert_eq!(remote.state(), State::Closed);
    assert_eq!(calls().len(), 4);
}

#[test]
fn a_connection_that_ends_with_the_app_is_not_reported() {
    let bench = Bench::new("remote-quit", "box", "app");
    let token = bench.remote.token.clone();
    changed(&token, State::Connected);
    windows_asked();
    changed(&token, State::Disconnected("gone".into()));
    assert_eq!(
        windows_asked(),
        1,
        "an end while the app runs is reported in the workspace's window"
    );
    changed(&token, State::Connected);
    set_quitting(true);
    changed(&token, State::Disconnected("killed".into()));
    set_quitting(false);
    assert_eq!(windows_asked(), 0, "quitting ends the connection without a sheet");
    assert_eq!(bench.remote.state(), State::Disconnected("killed".into()));
}

#[test]
fn connecting_shows_at_once_and_closing_ends_it() {
    let bench = Bench::new("remote-connect", "box", "app");
    let remote = &bench.remote;
    remote.connect();
    assert_eq!(remote.state(), State::Connecting);
    assert!(!remote.tried_password.get());
    remote.disconnect();
    assert_eq!(remote.state(), State::Closed);
    assert_eq!(calls(), ["changed", "changed"]);
}

#[test]
fn connecting_right_after_disconnecting_connects() {
    let bench = Bench::new("remote-quick", "box", "app");
    let remote = &bench.remote;
    for _ in 0..3 {
        remote.connect();
        remote.disconnect();
        assert_eq!(
            (remote.state(), remote.connection().state()),
            (State::Closed, State::Closed)
        );
    }
    calls();
    remote.connect();
    assert_eq!(calls(), ["changed"], "the click is taken though ssh still ends");
    assert_eq!(remote.state(), State::Connecting);
    remote.disconnect();
}

#[test]
fn a_state_that_is_over_once_the_main_thread_hears_it_does_not_show() {
    let bench = Bench::new("remote-late", "box", "app");
    let remote = &bench.remote;
    let (token, of) = (remote.token.clone(), Arc::downgrade(&remote.connection()));
    calls();
    heard(&token, &of, State::Connected);
    assert_eq!((remote.state(), calls().len()), (State::Closed, 0));
    heard(&token, &of, State::Closed);
    assert_eq!(calls(), ["changed"]);
    let other = Bench::new("remote-late-other", "box", "app");
    heard(&token, &Arc::downgrade(&other.remote.connection()), State::Closed);
    assert_eq!(calls().len(), 0, "another connection's state");
}

#[test]
fn pointing_elsewhere_takes_a_new_connection_and_forgets_the_home_folder_there() {
    let bench = Bench::new("remote-retarget", "box", "app");
    let remote = &bench.remote;
    remote.found(Some("/home/me".into()));
    let before = remote.connection();
    let elsewhere = Target {
        host: "other".into(),
        port: Some(2222),
        user: None,
        folder: "/srv/app".into(),
    };
    remote.retarget(elsewhere.clone());
    assert_eq!(remote.target(), elsewhere);
    assert_eq!(remote.connection().target(), &elsewhere);
    assert!(!Arc::ptr_eq(&before, &remote.connection()));
    assert!(remote.home.borrow().is_none());
    assert_eq!(remote.state(), State::Connecting);
    assert_eq!(remote.place(None), "other:2222:/srv/app");
    remote.disconnect();
}

#[test]
fn forgetting_removes_the_folders_on_this_mac() {
    let bench = Bench::new("remote-forget", "box", "app");
    let dir = bench.remote.base.parent().unwrap().to_path_buf();
    until("the workspace's folder is made", || bench.remote.base.is_dir());
    assert!(ide_remote::registry::bin_for(&bench.remote.base).is_some());
    bench.remote.forget();
    assert_eq!(bench.remote.state(), State::Closed);
    assert!(ide_remote::registry::bin_for(&bench.remote.base).is_none());
    until("the folders go", || !dir.exists());
}

#[test]
fn paths_from_there_name_the_copy_once_the_home_folder_there_is_known() {
    let bench = Bench::new("remote-here", "box", "app");
    let remote = &bench.remote;
    let base = remote.base.clone();
    assert_eq!(remote.here(&base.join("src/a.rs")), Some(base.join("src/a.rs")));
    assert_eq!(remote.here(Path::new("src/a.rs")), Some(base.join("src/a.rs")));
    assert_eq!(remote.here(Path::new("/home/me/app/src/a.rs")), None);
    assert_eq!(remote.place(None), "me@box:app");
    remote.found(Some("/home/me".into()));
    assert_eq!(
        remote.here(Path::new("/home/me/app/src/a.rs")),
        Some(base.join("src/a.rs"))
    );
    assert_eq!(remote.here(Path::new("/etc/hosts")), None);
    assert_eq!(remote.place(Some(Path::new("/home/me/app/src"))), "me@box:~/app/src");
    assert_eq!(remote.place(Some(Path::new("/tmp"))), "me@box:/tmp");
    remote.found(None);
    assert_eq!(remote.here(Path::new("/home/me/app/src/a.rs")), None);
    let home = Bench::new("remote-home", "box", "");
    assert_eq!(home.remote.place(None), "me@box:~");
}

#[test]
fn a_terminal_waits_for_the_connection_in_a_local_shell() {
    let bench = Bench::new("remote-terminal", "box", "app");
    let (program, args) = bench.remote.terminal_program("exec $SHELL -l");
    assert_eq!(program, Path::new("/bin/sh"));
    assert_eq!(args[0], "-c");
    assert!(args[1].contains("Verbinde mit me@box"), "{}", args[1]);
    assert!(args[1].contains("exec $SHELL -l"), "{}", args[1]);
}

#[test]
fn a_file_opens_at_once_unless_it_must_come_from_the_server_first() {
    let bench = Bench::new("remote-open", "box", "app");
    let remote = &bench.remote;
    let (opened, open) = opener();
    let missing = remote.base.join("ignored.log");
    assert!(
        remote.open_in_copy(&missing, open()),
        "closed: the copy's file opens as it is"
    );
    assert!(remote.open_in_copy(&remote.base, open()));
    assert!(
        !remote.open_in_copy(Path::new("/etc/hosts"), open()),
        "outside the folder there"
    );
    assert_eq!(*opened.borrow(), [missing.clone(), remote.base.clone()]);
    remote.show(State::Connected);
    assert!(remote.open_in_copy(Path::new("ignored.log"), open()));
    assert_eq!(opened.borrow().len(), 2, "it waits for the fetch");
    let id = remote.waiting.borrow()[0].0;
    remote.fetched(id + 1, missing.clone());
    assert_eq!(opened.borrow().len(), 2, "another fetch's answer opens nothing");
    remote.fetched(id, missing.clone());
    assert_eq!(opened.borrow().last(), Some(&missing));
    assert!(remote.waiting.borrow().is_empty());
}

type Forwarded = Arc<Mutex<Vec<Result<u16, String>>>>;

fn forward(remote: &Rc<Remote>, there: u16, heard: &Forwarded) {
    let heard = heard.clone();
    remote.forward(there, move |result| {
        heard.lock_ignoring_poison().push(result.map_err(|error| error.0));
    });
}

#[test]
fn a_port_is_forwarded_only_on_an_open_connection_and_once() {
    let bench = Bench::new("remote-forward", "box", "app");
    let remote = &bench.remote;
    let heard = Forwarded::default();
    forward(remote, 8080, &heard);
    assert_eq!(
        *heard.lock_ignoring_poison(),
        [Err("Keine Verbindung zum Server.".to_string())]
    );
    remote.forwards.borrow_mut().push((8080, 50_080));
    assert_eq!(remote.forwarded_to(8080), Some(50_080));
    assert_eq!(remote.forwarded_to(9090), None);
    forward(remote, 8080, &heard);
    assert_eq!(heard.lock_ignoring_poison().last(), Some(&Ok(50_080)));
    assert_eq!(remote.forwards(), [(8080, 50_080)]);
    remote.show(State::Closed);
    assert!(remote.forwards().is_empty());
}

/// The workspace with `copy` as its copy, whose server is a folder of this Mac.
fn on_copy(name: &str, copy: &Copy) -> Bench {
    let bench = Bench::on(name, copy, "box");
    *bench.remote.mirror.lock_ignoring_poison() = copy.mirror.clone();
    copy.mirror.set_listing(Listing::Find);
    bench
}

#[test]
fn git_and_the_tools_wait_until_the_user_lets_the_workspace_run_programs_there() {
    let copy = Copy::new("remote-runs", &[("a.txt", "one")]);
    let bench = on_copy("remote-runs-bench", &copy);
    let remote = &bench.remote;
    assert!(matches!(remote.git_place(), ide_git::Where::Waits));
    assert!(!remote.runs_there());
    copy.mirror.allow_running();
    copy.mirror.wait();
    assert!(remote.runs_there());
    let ide_git::Where::There(server) = remote.git_place() else {
        panic!("git runs there once allowed");
    };
    let a = copy.root.join("a.txt");
    let there = copy.server.canonicalize().unwrap().join("a.txt");
    assert_eq!(server.there(&a), Some(there.clone()));
    assert_eq!(remote.current_git_server().there(&a), Some(there.clone()));
    let paths = remote.paths_here(&copy.root);
    assert_eq!(
        paths.line(&format!("{}:3: boom", there.display())),
        format!("{}:3: boom", a.display())
    );
}

#[test]
fn the_copy_follows_the_server_only_while_connected() {
    let copy = Copy::new("remote-sync", &[("a.txt", "one")]);
    let bench = on_copy("remote-sync-bench", &copy);
    let remote = &bench.remote;
    std::fs::write(copy.server.join("b.txt"), "bee").unwrap();
    let b = copy.root.join("b.txt");
    remote.sync(Trigger::Focus);
    copy.mirror.wait();
    assert!(!copy.mirror.holds(&b), "no round without a connection");
    remote.show(State::Connected);
    remote.sync(Trigger::Focus);
    copy.mirror.wait();
    assert!(copy.mirror.holds(&b));
    assert!(remote.store().holds(&b), "the store reaches the copy the workspace has");
    (remote.watcher_hook())(std::slice::from_ref(&b));
    copy.mirror.wait();
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "bee");
}
