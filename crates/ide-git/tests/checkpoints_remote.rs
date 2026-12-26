//! Checkpoints of a remote workspace (phase 16 stage 7a): taken, finished and restored on a server that is a shell of
//! this Mac, in a repository there and in a folder outside git, while the copy here is only a path.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers, which the allow-*-in-tests settings miss"
)]

#[expect(dead_code, reason = "each test file uses a different part of the helpers")]
mod common;

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::{Scratch, read, write};
use ide_git::{CheckpointThread, Checkpoints, Git, Job, Ran, Restore, RestoreOptions, Server};
use ide_remote::path_map::PathMap;

/// A server whose folder `there` the empty folder `copy` stands for; every job runs in a shell of this Mac.
struct Shell {
    map: PathMap,
    env: Vec<(String, String)>,
    jobs: AtomicUsize,
    follows: AtomicUsize,
}

impl Server for Shell {
    fn there(&self, path: &Path) -> Option<PathBuf> {
        self.map.to_there(path)
    }

    fn here(&self, path: &Path) -> Option<PathBuf> {
        self.map.to_here(path)
    }

    fn run(&self, job: &Job<'_>) -> io::Result<Ran> {
        self.jobs.fetch_add(1, Ordering::Relaxed);
        let path = self.env.iter().find(|(name, _)| name == "PATH").map(|(_, value)| value);
        let program = if job.program.contains('/') {
            PathBuf::from(job.program)
        } else {
            path.into_iter()
                .flat_map(|path| path.split(':'))
                .map(|dir| Path::new(dir).join(job.program))
                .find(|candidate| candidate.is_file())
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?
        };
        let mut child = Command::new(program)
            .args(job.args)
            .current_dir(job.dir)
            .env_clear()
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .envs(job.env.iter().map(|(k, v)| (k, v)))
            .stdin(if job.input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let (Some(input), Some(mut stdin)) = (job.input, child.stdin.take()) {
            let input = input.to_vec();
            std::thread::spawn(move || stdin.write_all(&input));
        }
        let out = child.wait_with_output()?;
        Ok(Ran {
            code: out.status.code().unwrap_or(-1),
            stdout: out.stdout,
            stderr: out.stderr,
            trace: None,
        })
    }

    fn changed(&self) {}

    fn follow(&self) {
        self.follows.fetch_add(1, Ordering::Relaxed);
    }
}

/// The server's folder, the copy that stands for it, the server and a git running there.
struct Bench {
    scratch: Scratch,
    there: PathBuf,
    copy: PathBuf,
    shell: Arc<Shell>,
    git: Git,
}

impl Bench {
    /// A bench whose folder there is `there`, filled by `make` before the copy and the server exist.
    fn new(name: &str, make: impl FnOnce(&Scratch) -> PathBuf) -> Bench {
        let scratch = Scratch::new(name);
        let there = make(&scratch).canonicalize().unwrap();
        let copy = scratch.path("copy");
        std::fs::create_dir_all(&copy).unwrap();
        let shell = Arc::new(Shell {
            map: PathMap::new(&copy, &there),
            env: scratch.environment(),
            jobs: AtomicUsize::new(0),
            follows: AtomicUsize::new(0),
        });
        let git = scratch.git().there(shell.clone());
        Bench {
            scratch,
            there,
            copy,
            shell,
            git,
        }
    }

    fn follows(&self) -> usize {
        self.shell.follows.load(Ordering::Relaxed)
    }
}

fn thread(name: &str) -> CheckpointThread {
    CheckpointThread::new(name).unwrap()
}

/// What is left of the scratch indexes in `git_dir` there.
fn scratch_indexes(git_dir: &Path) -> Vec<String> {
    std::fs::read_dir(git_dir)
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with("ide-checkpoint-index"))
        .collect()
}

/// A turn of the agent there, the rewind, and what the restore brings back.
fn turn_and_rewind(bench: &Bench, checkpoints: &Checkpoints) {
    let (there, copy) = (&bench.there, &bench.copy);
    let buffers = vec![(copy.join("a.txt"), b"unsaved in the editor\n".to_vec())];
    let created = checkpoints.create(&thread("remote-1"), "prompt", &buffers).unwrap();
    assert!(created.skipped.is_empty(), "{:?}", created.skipped);

    write(there, "a.txt", "changed by the agent\n");
    write(there, "agent/new.txt", "made by the agent\n");
    std::fs::remove_file(there.join("b.txt")).unwrap();
    let finished = checkpoints.finish(&created.checkpoint).unwrap();
    assert!(finished.finished);
    let follows = bench.follows();

    let done = match checkpoints.restore(&finished, &RestoreOptions::default()).unwrap() {
        Restore::Restored(done) => done,
        Restore::UserChanges(files) => panic!("no user changes were made: {files:?}"),
    };
    assert_eq!(read(there, "a.txt"), "a\n", "the server's file is back");
    assert_eq!(read(there, "b.txt"), "b\n", "the deleted file is back there");
    assert!(
        !there.join("agent").exists(),
        "the agent's file and its folder are gone there"
    );
    assert_eq!(done.removed, vec![PathBuf::from("agent/new.txt")]);
    assert_eq!(
        done.buffers,
        vec![(PathBuf::from("a.txt"), b"unsaved in the editor\n".to_vec())]
    );
    assert_eq!(
        bench.follows(),
        follows + 1,
        "the copy follows the restore before it returns"
    );
    let left: Vec<_> = std::fs::read_dir(copy).unwrap().collect();
    assert!(left.is_empty(), "nothing is written into the copy here: {left:?}");
}

#[test]
fn a_rewind_in_a_repository_there_resets_the_server_and_hands_back_the_buffers() {
    let bench = Bench::new("there-repo", |scratch| {
        let repository = scratch.repository("server", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
        repository.root().to_path_buf()
    });
    let checkpoints = Checkpoints::open(&bench.git, &bench.copy).unwrap();
    assert!(checkpoints.in_repository());
    assert_eq!(checkpoints.root(), bench.copy);
    turn_and_rewind(&bench, &checkpoints);

    let refs = bench.scratch.raw(
        &bench.there,
        &["for-each-ref", "--format=%(refname)", "refs/ide-checkpoints"],
    );
    assert_eq!(
        refs.lines().collect::<Vec<_>>(),
        ["refs/ide-checkpoints/remote-1/1", "refs/ide-checkpoints/remote-1/2"],
        "the refs are in the repository there"
    );
    let status = bench.scratch.raw(&bench.there, &["status", "--porcelain"]);
    assert!(
        status.is_empty(),
        "the working tree and the index are as committed: {status}"
    );
    assert!(scratch_indexes(&bench.there.join(".git")).is_empty());
    assert!(bench.shell.jobs.load(Ordering::Relaxed) > 0);

    assert_eq!(checkpoints.delete_thread(&thread("remote-1")).unwrap(), 2);
    let refs = bench
        .scratch
        .raw(&bench.there, &["for-each-ref", "refs/ide-checkpoints"]);
    assert!(refs.is_empty(), "{refs}");
}

#[test]
fn untracked_files_there_are_sized_there_and_large_ones_left_out() {
    let bench = Bench::new("there-sizes", |scratch| {
        let repository = scratch.repository("server", &[("a.txt", "a\n")]);
        repository.root().to_path_buf()
    });
    write(&bench.there, "small name with spaces.txt", "s\n");
    write(&bench.there, "large.bin", &"x".repeat(4096));
    std::os::unix::fs::symlink("a.txt", bench.there.join("link")).unwrap();
    let checkpoints = Checkpoints::open(&bench.git, &bench.copy)
        .unwrap()
        .with_max_file_size(1024);
    let created = checkpoints.create(&thread("sizes"), "sizes", &[]).unwrap();
    assert_eq!(created.skipped, vec![PathBuf::from("large.bin")]);
    std::fs::remove_file(bench.there.join("small name with spaces.txt")).unwrap();
    std::fs::remove_file(bench.there.join("link")).unwrap();
    let restored = checkpoints
        .restore(&created.checkpoint, &RestoreOptions::default())
        .unwrap();
    assert!(matches!(restored, Restore::Restored(_)), "{restored:?}");
    assert_eq!(read(&bench.there, "small name with spaces.txt"), "s\n");
    assert_eq!(
        std::fs::read_link(bench.there.join("link")).unwrap(),
        PathBuf::from("a.txt")
    );
}

#[test]
fn a_folder_there_outside_git_keeps_its_store_in_the_state_folder_there() {
    let bench = Bench::new("there-folder", |scratch| {
        let folder = scratch.path("plain");
        write(&folder, "a.txt", "a\n");
        write(&folder, "b.txt", "b\n");
        write(&folder, "node_modules/pkg/index.js", "dependency\n");
        folder
    });
    let checkpoints = Checkpoints::open(&bench.git, &bench.copy).unwrap();
    assert!(!checkpoints.in_repository());
    turn_and_rewind(&bench, &checkpoints);
    assert!(!bench.there.join(".git").exists());

    let base = bench.scratch.path("home/.local/state/ide-checkpoints");
    let stores: Vec<PathBuf> = std::fs::read_dir(&base)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(stores.len(), 1, "{stores:?}");
    assert!(stores[0].join("HEAD").is_file());
    assert!(scratch_indexes(&stores[0]).is_empty());

    let again = Checkpoints::open(&bench.git, &bench.copy).unwrap();
    assert_eq!(again.list(None).unwrap().len(), 2, "the store there is found again");

    bench.scratch.raw(
        &bench.there,
        &[
            "--git-dir",
            stores[0].to_str().unwrap(),
            "config",
            "ide.folder",
            "/elsewhere",
        ],
    );
    assert!(
        Checkpoints::open(&bench.git, &bench.copy).is_err(),
        "a store of another folder is refused"
    );
}

#[test]
fn before_the_users_yes_no_checkpoint_is_taken_there() {
    struct Refusing(Shell);
    impl Server for Refusing {
        fn there(&self, path: &Path) -> Option<PathBuf> {
            self.0.there(path)
        }
        fn here(&self, path: &Path) -> Option<PathBuf> {
            self.0.here(path)
        }
        fn run(&self, _: &Job<'_>) -> io::Result<Ran> {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        }
        fn changed(&self) {}
    }
    let bench = Bench::new("there-refused", |scratch| {
        scratch.repository("server", &[("a.txt", "a\n")]).root().to_path_buf()
    });
    let refusing = Arc::new(Refusing(Shell {
        map: PathMap::new(&bench.copy, &bench.there),
        env: Vec::new(),
        jobs: AtomicUsize::new(0),
        follows: AtomicUsize::new(0),
    }));
    let git = bench.scratch.git().there(refusing);
    assert!(Checkpoints::open(&git, &bench.copy).is_err());
    let refs = bench
        .scratch
        .raw(&bench.there, &["for-each-ref", "refs/ide-checkpoints"]);
    assert!(refs.is_empty());
}

#[test]
fn a_rewind_there_deletes_no_file_that_was_ignored_and_reports_one_that_is_by_now() {
    let bench = Bench::new("there-ignored", |scratch| {
        let repository = scratch.repository("server", &[(".gitignore", ".env\n"), ("a.txt", "a\n")]);
        repository.root().to_path_buf()
    });
    let there = &bench.there;
    write(there, ".env", "the user's secret\n");
    write(there, "local.toml", "before\n");
    let checkpoints = Checkpoints::open(&bench.git, &bench.copy).unwrap();
    let turn = checkpoints
        .create(&thread("ignored"), "prompt", &[])
        .unwrap()
        .checkpoint;
    write(there, ".gitignore", "local.toml\n");
    let turn = checkpoints.finish(&turn).unwrap();
    write(there, "local.toml", "the user's later edit\n");
    let outcome = checkpoints.restore(&turn, &RestoreOptions::default()).unwrap();
    assert_eq!(outcome, Restore::UserChanges(vec![PathBuf::from("local.toml")]));
    let force = RestoreOptions {
        force: true,
        ..RestoreOptions::default()
    };
    let Restore::Restored(done) = checkpoints.restore(&turn, &force).unwrap() else {
        panic!("a forced restore reports nothing")
    };
    assert_eq!(read(there, ".env"), "the user's secret\n");
    assert_eq!(read(there, "local.toml"), "before\n");
    checkpoints.restore(&done.undo, &force).unwrap();
    assert_eq!(read(there, "local.toml"), "the user's later edit\n");
}
