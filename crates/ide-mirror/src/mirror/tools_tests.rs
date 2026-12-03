//! Tools on a server that is a `/bin/sh` of this Mac (E216): output streams back, a followed file comes back whole,
//! the end of the session's input ends the program there, and nothing runs before the user's yes.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_core::LockIgnoringPoison;
use ide_process::{Ending, Kind, Supervisor};

use super::{Start, free_port, script};
use crate::copy::prepare;
use crate::testing::Local;
use crate::{Mirror, Trigger};

struct Bench {
    server: PathBuf,
    root: PathBuf,
    mirror: Mirror,
    _dir: ide_core::testing::Scratch,
}

impl Bench {
    fn new(name: &str) -> Bench {
        let dir = ide_core::testing::scratch(name);
        let server = dir.join("server");
        std::fs::create_dir_all(server.join("sub")).unwrap();
        let root = dir.join("workspace").join("copy");
        prepare(&root).unwrap();
        let local = Arc::new(Local::new(&server));
        *local.env.lock_ignoring_poison() = vec![("PATH".into(), std::env::var("PATH").unwrap_or_default())];
        let mirror = Mirror::new(root.clone(), server.to_string_lossy().into_owned(), local, |_| {});
        Bench {
            server: server.canonicalize().unwrap(),
            root,
            mirror,
            _dir: dir,
        }
    }

    fn allowed(&self) {
        self.mirror.sync_now(Trigger::Connected);
        self.mirror.allow_running();
        self.mirror.wait();
    }

    fn start(&self, program: &str, args: &[&str]) -> Start {
        Start {
            dir: self.root.join("sub"),
            program: program.into(),
            args: args.iter().map(|arg| (*arg).to_string()).collect(),
            ..Start::default()
        }
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.mirror.close();
        let _ = crate::copy::remove(self.root.parent().unwrap());
    }
}

fn read_all(mut pipe: impl Read) -> String {
    let mut text = String::new();
    let _ = pipe.read_to_string(&mut text);
    text
}

fn until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn nothing_starts_there_before_the_user_lets_it() {
    let bench = Bench::new("tools-there-refused");
    let mark = bench.server.join("ran");
    let start = bench.start("touch", &[&mark.to_string_lossy()]);
    bench.mirror.sync_now(Trigger::Connected);
    let refused = bench.mirror.start_there(&start, Kind::Tool, "touch").err().unwrap();
    assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
    assert_eq!(
        bench.mirror.forward_port(3000).unwrap_err().kind(),
        std::io::ErrorKind::PermissionDenied
    );
    std::thread::sleep(Duration::from_millis(300));
    assert!(!mark.exists());
}

#[test]
fn a_run_streams_its_output_and_the_followed_file_and_ends_with_its_code() {
    let bench = Bench::new("tools-there-run");
    bench.allowed();
    let scratch = bench.mirror.scratch_there();
    let results = format!("{scratch}/results.jsonl");
    let mut start = bench.start(
        "/bin/sh",
        &[
            "-c",
            "cat \"$PLUGIN\"; echo \" $GREETING in $(pwd -P)\"; echo oops >&2;\
             printf 'one\\n' >>\"$RESULTS\"; sleep 0.5; printf 'two\\n' >>\"$RESULTS\"; exit 3",
        ],
    );
    start.env = vec![
        ("GREETING".into(), "hello".into()),
        ("RESULTS".into(), results.clone()),
        ("PLUGIN".into(), format!("{scratch}/conf/plugin.txt")),
    ];
    start.files = vec![
        (format!("{scratch}/conf/plugin.txt"), "it's written first".into()),
        (results.clone(), String::new()),
    ];
    start.follow = Some(results);
    start.scratch = Some(scratch.clone());
    let started = bench.mirror.start_there(&start, Kind::Test, "a run").unwrap();
    let errors = std::thread::spawn(move || read_all(started.stderr));
    let output = read_all(started.stdout);
    let ending = Supervisor::global().wait(started.id, Duration::from_secs(20));
    drop(started.stdin);
    assert_eq!(ending, Some(Ending::Code(3)));
    assert_eq!(
        output,
        format!(
            "it's written first hello in {}\noops\n",
            bench.server.join("sub").display()
        )
    );
    assert_eq!(
        errors.join().unwrap(),
        "one\ntwo\n",
        "the followed file comes back whole"
    );
    assert!(!Path::new(&scratch).exists(), "the run's folder goes with it");
}

#[test]
fn the_end_of_the_sessions_input_ends_the_program_and_its_children_there() {
    let bench = Bench::new("tools-there-stop");
    bench.allowed();
    let pids = bench.server.join("pids");
    let mark = bench.server.join("still-running");
    let script = format!(
        "sleep 30 & echo $! >{p}; echo $$ >>{p}; wait; touch {m}",
        p = crate::scripts::quote(&pids.to_string_lossy()),
        m = crate::scripts::quote(&mark.to_string_lossy())
    );
    let started = bench
        .mirror
        .start_there(&bench.start("/bin/sh", &["-c", &script]), Kind::Tool, "endless")
        .unwrap();
    until("the program started", || {
        std::fs::read_to_string(&pids).is_ok_and(|text| text.lines().count() == 2)
    });
    drop(started.stdin);
    let ending = Supervisor::global().wait(started.id, Duration::from_secs(20));
    assert!(ending.is_some_and(|ending| ending != Ending::Code(0)), "{ending:?}");
    for pid in std::fs::read_to_string(&pids).unwrap().lines() {
        let alive = std::process::Command::new("/bin/kill")
            .args(["-0", pid])
            .status()
            .unwrap()
            .success();
        assert!(!alive, "process {pid} still runs there");
    }
    assert!(!mark.exists());

    let again = bench
        .mirror
        .start_there(&bench.start("/bin/sleep", &["30"]), Kind::Tool, "stopped")
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    Supervisor::global().stop(again.id, Duration::from_secs(2));
    assert!(Supervisor::global().wait(again.id, Duration::from_secs(20)).is_some());
}

#[test]
fn a_program_that_reads_its_input_gets_the_sessions_input() {
    let bench = Bench::new("tools-there-input");
    bench.allowed();
    let mut start = bench.start("cat", &[]);
    start.input = true;
    let mut started = bench.mirror.start_there(&start, Kind::Tool, "cat").unwrap();
    started.stdin.write_all(b"Content-Length: 2\r\n\r\n{}").unwrap();
    drop(started.stdin);
    assert_eq!(read_all(started.stdout), "Content-Length: 2\r\n\r\n{}");
    assert_eq!(
        Supervisor::global().wait(started.id, Duration::from_secs(20)),
        Some(Ending::Code(0))
    );
}

#[test]
fn paths_map_between_the_copy_and_the_folder_there_and_files_stay_in_the_runs_folder() {
    let bench = Bench::new("tools-there-paths");
    bench.allowed();
    let there = bench.mirror.there(&bench.root.join("sub/a.go")).unwrap();
    assert!(there.ends_with("server/sub/a.go"), "{there:?}");
    let folder = bench.mirror.there(&bench.root).unwrap();
    assert!(!folder.to_string_lossy().ends_with('/'), "the folder there: {folder:?}");
    assert_eq!(bench.mirror.here(&there), Some(bench.root.join("sub/a.go")));
    assert_eq!(bench.mirror.there(Path::new("/elsewhere/a.go")), None);
    assert_eq!(bench.mirror.here(Path::new("/elsewhere/a.go")), None);
    let mut start = bench.start("true", &[]);
    start.scratch = Some("/tmp/ide-run-x".into());
    for outside in ["/tmp/elsewhere", "/tmp/ide-run-x/../escape", "/tmp/ide-run-xy/f"] {
        start.files = vec![(outside.into(), String::new())];
        assert!(script(&start, "/srv", None).is_err(), "{outside}");
    }
    start.files = Vec::new();
    start.env = vec![("A;rm".into(), String::new())];
    assert!(script(&start, "/srv", None).is_err());
    let mut outside = bench.start("true", &[]);
    outside.dir = PathBuf::from("/elsewhere");
    assert!(bench.mirror.start_there(&outside, Kind::Tool, "true").is_err());
}

#[test]
fn a_forwarded_port_is_the_same_where_it_is_free_here() {
    let taken = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = taken.local_addr().unwrap().port();
    assert_ne!(free_port(port).unwrap(), port);
    drop(taken);
    assert_eq!(free_port(port).unwrap(), port);
    assert_ne!(free_port(80).unwrap(), 80, "a port below 1024 is never taken here");
}

#[test]
fn a_path_in_a_runs_folder_names_that_folder() {
    let bench = Bench::new("tools-there-scratch");
    let scratch = bench.mirror.scratch_there();
    assert_ne!(
        scratch,
        bench.mirror.scratch_there(),
        "every run has a folder of its own"
    );
    assert_eq!(
        Mirror::scratch_of(&format!("{scratch}/conf/plugin.py")).as_deref(),
        Some(scratch.as_str())
    );
    assert_eq!(Mirror::scratch_of(&scratch).as_deref(), Some(scratch.as_str()));
    assert_eq!(Mirror::scratch_of("/tmp/ide-run-../etc"), None);
    assert_eq!(Mirror::scratch_of("/tmp/other/x"), None);
}
