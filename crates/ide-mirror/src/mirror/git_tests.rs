//! Git on a server that is a `/bin/sh` of this Mac, in a real repository of a scratch folder (E212).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_core::{Cancel, LockIgnoringPoison};
use ide_git::{
    CommitOptions, DiffSource, Error, Git, Policy, PushOptions, Repository, SecretScan, StashOptions, StatusOptions,
    Unstash,
};
use ide_process::Supervisor;

use super::split_trace;
use crate::copy::prepare;
use crate::testing::Local;
use crate::{Mirror, Report, Trigger};

/// A token in the shape of gitleaks' `github-pat` rule; it grants nothing.
const FAKE_TOKEN: &str = "ghp_1234567890abcdefghijABCDEFGHIJ123456";

/// A home and a project folder of the "server", its copy, and the mirror between them.
struct Bench {
    home: PathBuf,
    server: PathBuf,
    root: PathBuf,
    mirror: Mirror,
    reports: Arc<Mutex<Vec<Report>>>,
    _dir: ide_core::testing::Scratch,
}

impl Bench {
    /// The bench whose project is `project` below the home folder there.
    fn new(name: &str, project: &str) -> Bench {
        let dir = ide_core::testing::scratch(name);
        let home = dir.join("home");
        let server = home.join(project);
        std::fs::create_dir_all(&server).unwrap();
        std::fs::write(
            home.join(".gitconfig"),
            "[user]\n\tname = Test\n\temail = test@example.com\n[commit]\n\tgpgsign = false\n[init]\n\tdefaultBranch = main\n",
        )
        .unwrap();
        let root = dir.join("workspace").join("copy");
        prepare(&root).unwrap();
        let local = Arc::new(Local::new(&server));
        *local.env.lock_ignoring_poison() = environment(&home);
        let reports = Arc::new(Mutex::new(Vec::new()));
        let heard = reports.clone();
        let mirror = Mirror::new(
            root.clone(),
            server.to_string_lossy().into_owned(),
            local,
            move |report| heard.lock_ignoring_poison().push(report),
        );
        Bench {
            home: home.canonicalize().unwrap(),
            server: server.canonicalize().unwrap(),
            root,
            mirror,
            reports,
            _dir: dir,
        }
    }

    /// Runs `script` in `dir` of the server as its user, outside the app.
    fn sh(&self, dir: &Path, script: &str) -> String {
        let out = Command::new("/bin/sh")
            .args(["-c", script])
            .current_dir(dir)
            .envs(environment(&self.home))
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{script}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// Connects and lets the workspace run programs there.
    fn allowed(&self) {
        self.mirror.sync_now(Trigger::Connected);
        self.mirror.allow_running();
        self.mirror.wait();
    }

    fn git(&self) -> Git {
        Git::new(&Supervisor::new(), std::env::vars().collect()).there(self.mirror.git_server())
    }

    fn repository(&self, policy: Policy) -> Repository {
        self.git().discover(&self.root, policy).unwrap()
    }

    fn copy(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.root.join(path)).ok()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.mirror.close();
        let _ = crate::copy::remove(self.root.parent().unwrap());
    }
}

/// The server user's variables: a home of the test's own, so no configuration of this Mac's user takes part.
fn environment(home: &Path) -> Vec<(String, String)> {
    vec![
        ("HOME".into(), home.to_string_lossy().into_owned()),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
        ("PATH".into(), std::env::var("PATH").unwrap_or_default()),
    ]
}

/// A repository there with one commit of `a.txt`.
fn repository_there(bench: &Bench) {
    std::fs::write(
        bench.server.join("a.txt"),
        "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n",
    )
    .unwrap();
    bench.sh(&bench.server, "git init -q && git add a.txt && git commit -qm first");
}

#[test]
fn nothing_runs_there_before_the_user_lets_it_and_the_listing_turns_to_git_after() {
    let bench = Bench::new("git-there-trust", "p");
    repository_there(&bench);
    std::fs::write(bench.server.join("ignored.log"), "x\n").unwrap();
    std::fs::write(bench.server.join(".gitignore"), "*.log\n").unwrap();
    bench.mirror.sync_now(Trigger::Connected);
    assert_eq!(bench.mirror.runs_there(), Some(false));
    assert!(
        bench.reports.lock_ignoring_poison().contains(&Report::RunsThere(false)),
        "{:?}",
        bench.reports.lock_ignoring_poison()
    );
    let refused = bench.git().discover(&bench.root, Policy::Trusted).unwrap_err();
    assert!(
        matches!(&refused, Error::Io(error) if error.kind() == std::io::ErrorKind::PermissionDenied),
        "{refused:?}"
    );
    bench.mirror.allow_running();
    bench.mirror.wait();
    assert_eq!(bench.mirror.runs_there(), Some(true));
    assert!(bench.reports.lock_ignoring_poison().contains(&Report::RunsThere(true)));
    std::fs::write(bench.server.join("later.log"), "x\n").unwrap();
    bench.mirror.sync_now(Trigger::Focus);
    assert_eq!(
        bench.copy("later.log"),
        None,
        "git's listing leaves out what .gitignore names"
    );

    let again = Mirror::new(
        bench.root.clone(),
        bench.server.to_string_lossy().into_owned(),
        Arc::new({
            let local = Local::new(&bench.server);
            *local.env.lock_ignoring_poison() = environment(&bench.home);
            local
        }),
        |_| {},
    );
    bench.mirror.close();
    again.sync_now(Trigger::Connected);
    assert_eq!(again.runs_there(), Some(true), "the answer is kept beside the copy");
    again.close();
}

#[test]
fn status_hunks_commit_discard_and_stash_run_there_and_the_copy_follows() {
    let bench = Bench::new("git-there-panel", "p");
    repository_there(&bench);
    bench.allowed();
    let repository = bench.repository(Policy::Trusted);
    assert_eq!(repository.root(), bench.root.as_path());
    assert!(bench.git().is_there());
    assert!(!bench.root.join(".git").exists(), "the copy has no .git");

    std::fs::write(
        bench.server.join("a.txt"),
        "ONE\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nTEN\n",
    )
    .unwrap();
    let status = repository.status(StatusOptions::default()).unwrap();
    assert_eq!(status.entries.len(), 1);
    assert_eq!(status.entries[0].path, PathBuf::from("a.txt"));
    let diff = repository
        .diff_entry(&status.entries[0], DiffSource::Unstaged)
        .unwrap()
        .unwrap();
    assert_eq!(diff.hunks.len(), 2, "{diff:?}");
    repository.stage_hunks(&diff, &[0]).unwrap();
    let staged = bench.sh(&bench.server, "git diff --cached");
    assert!(staged.contains("+ONE") && !staged.contains("+TEN"), "{staged}");

    let id = repository.commit("first hunk", CommitOptions::default()).unwrap();
    assert_eq!(repository.head().unwrap(), Some(id));
    repository.discard(&["a.txt"]).unwrap();
    assert_eq!(
        std::fs::read_to_string(bench.server.join("a.txt"))
            .unwrap()
            .lines()
            .last(),
        Some("ten")
    );
    bench.mirror.wait();
    assert!(
        bench
            .copy("a.txt")
            .is_some_and(|text| text.starts_with("ONE\n") && text.ends_with("ten\n")),
        "the copy follows the discard: {:?}",
        bench.copy("a.txt")
    );

    std::fs::write(bench.server.join("untracked.txt"), "new\n").unwrap();
    ide_git::delete_untracked(&repository, &["untracked.txt"]).unwrap();
    assert!(
        !bench.server.join("untracked.txt").exists(),
        "an untracked file is deleted there, not in the copy"
    );

    std::fs::write(bench.server.join("a.txt"), "stashed\n").unwrap();
    assert!(repository.stashes().push(&StashOptions::default()).unwrap());
    let stashes = repository.stashes().list().unwrap();
    assert_eq!(stashes.len(), 1);
    assert!(
        std::fs::read_to_string(bench.server.join("a.txt"))
            .unwrap()
            .starts_with("ONE")
    );
    repository.stashes().apply(&stashes[0], Unstash::Pop).unwrap();
    assert_eq!(
        std::fs::read_to_string(bench.server.join("a.txt")).unwrap(),
        "stashed\n"
    );
    assert!(repository.stashes().list().unwrap().is_empty());
    bench.mirror.wait();
    assert_eq!(bench.copy("a.txt").as_deref(), Some("stashed\n"));

    let (id, head) = bench
        .git()
        .head_file(&bench.root.join("a.txt"), Policy::Trusted)
        .unwrap()
        .unwrap();
    assert_eq!(Some(id), repository.head().unwrap());
    assert!(head.starts_with(b"ONE\n"), "the change marks compare with HEAD there");
}

#[test]
fn a_push_goes_to_a_bare_repository_there() {
    let bench = Bench::new("git-there-push", "p");
    repository_there(&bench);
    let bare = bench.home.join("remote.git");
    bench.sh(&bench.home, "git init -q --bare remote.git");
    bench.sh(
        &bench.server,
        &format!(
            "git remote add origin '{}' && git push -q -u origin main",
            bare.display()
        ),
    );
    bench.allowed();
    let repository = bench.repository(Policy::Trusted);
    std::fs::write(bench.server.join("b.txt"), "b\n").unwrap();
    repository.stage(&["b.txt"]).unwrap();
    let id = repository.commit("second", CommitOptions::default()).unwrap();
    let outcome = repository
        .push(&PushOptions::default(), &mut |_| {}, &Cancel::new())
        .unwrap();
    assert!(!outcome.refs.is_empty(), "{outcome:?}");
    let there = bench.sh(&bare, "git rev-parse main");
    assert_eq!(there.trim(), id.to_string());
}

#[test]
fn a_cancelled_push_leaves_no_process_there() {
    let bench = Bench::new("git-there-cancel", "p");
    repository_there(&bench);
    bench.sh(&bench.home, "git init -q --bare remote.git");
    let pid = bench.home.join("hook.pid");
    bench.sh(
        &bench.server,
        &format!(
            "git remote add origin ../remote.git && printf '#!/bin/sh\\necho $$ >%s\\nsleep 60\\n' '{}' >.git/hooks/pre-push && chmod +x .git/hooks/pre-push",
            pid.display()
        ),
    );
    bench.allowed();
    let repository = bench.repository(Policy::Trusted);
    let cancel = Cancel::new();
    let later = cancel.clone();
    let watched = pid.clone();
    let canceller = std::thread::spawn(move || {
        ide_core::testing::eventually(Duration::from_secs(20), "the hook started", || watched.exists());
        later.cancel();
    });
    let options = PushOptions {
        remote: Some("origin".into()),
        refspec: Some("main".into()),
        set_upstream: false,
    };
    let started = Instant::now();
    let pushed = repository.push(&options, &mut |_| {}, &cancel);
    canceller.join().unwrap();
    assert!(matches!(pushed, Err(Error::Cancelled)), "{pushed:?}");
    assert!(started.elapsed() < Duration::from_secs(30));
    let hook = std::fs::read_to_string(&pid).unwrap();
    ide_core::testing::eventually(
        Duration::from_secs(10),
        &format!("the hook {} ended", hook.trim()),
        || {
            !Command::new("/bin/kill")
                .args(["-0", hook.trim()])
                .status()
                .unwrap()
                .success()
        },
    );
}

#[test]
fn a_repository_above_the_folder_there_gives_no_repository() {
    let bench = Bench::new("git-there-home", "project");
    bench.sh(&bench.home, "git init -q");
    std::fs::write(bench.server.join("a.txt"), "a\n").unwrap();
    bench.allowed();
    let found = bench.git().discover(&bench.root, Policy::Trusted);
    assert!(matches!(found, Err(Error::NotARepository { .. })), "{found:?}");
}

#[test]
fn an_untrusted_repository_runs_no_hooks_there_and_a_trusted_one_names_the_failing_hook() {
    let bench = Bench::new("git-there-hooks", "p");
    repository_there(&bench);
    let mark = bench.home.join("hook-ran");
    bench.sh(
        &bench.server,
        &format!(
            "printf '#!/bin/sh\\ntouch %s\\nexit 1\\n' '{}' >.git/hooks/pre-commit && chmod +x .git/hooks/pre-commit",
            mark.display()
        ),
    );
    bench.allowed();
    let untrusted = bench.repository(Policy::Untrusted);
    std::fs::write(bench.server.join("b.txt"), "b\n").unwrap();
    untrusted.stage(&["b.txt"]).unwrap();
    untrusted.commit("no hooks", CommitOptions::default()).unwrap();
    assert!(!mark.exists(), "the pre-commit hook ran");

    let trusted = bench.repository(Policy::Trusted);
    std::fs::write(bench.server.join("c.txt"), "c\n").unwrap();
    trusted.stage(&["c.txt"]).unwrap();
    let refused = trusted.commit("hooks", CommitOptions::default());
    assert!(
        matches!(&refused, Err(Error::HookFailed { hook, .. }) if hook == "pre-commit"),
        "{refused:?}"
    );
    assert!(mark.exists());
}

#[test]
fn gitleaks_on_this_mac_finds_a_secret_staged_there() {
    if !["/opt/homebrew/bin", "/usr/local/bin"]
        .iter()
        .any(|dir| Path::new(dir).join("gitleaks").exists())
    {
        eprintln!("gitleaks is not installed here; skipped");
        return;
    }
    let bench = Bench::new("git-there-gitleaks", "p");
    repository_there(&bench);
    bench.allowed();
    let repository = bench.repository(Policy::Trusted);
    std::fs::write(bench.server.join("s.env"), format!("token = \"{FAKE_TOKEN}\"\n")).unwrap();
    repository.stage(&["s.env"]).unwrap();
    match repository.scan_staged().unwrap() {
        SecretScan::Found(findings) => {
            assert_eq!(findings.len(), 1);
            assert_eq!(findings[0].file, PathBuf::from("s.env"));
            assert_eq!(findings[0].line, 1);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_checkpoint_there_is_taken_and_restored_and_the_copy_follows_before_the_restore_returns() {
    let bench = Bench::new("git-there-checkpoint", "p");
    repository_there(&bench);
    bench.allowed();
    let original = bench.copy("a.txt").unwrap();
    let checkpoints = ide_git::Checkpoints::open(&bench.git(), &bench.root).unwrap();
    assert!(checkpoints.in_repository());
    let thread = ide_git::CheckpointThread::new("remote").unwrap();
    let buffers = [(bench.root.join("a.txt"), b"unsaved".to_vec())];
    let created = checkpoints.create(&thread, "prompt", &buffers).unwrap();

    std::fs::write(bench.server.join("a.txt"), "agent\n").unwrap();
    std::fs::write(bench.server.join("b.txt"), "new\n").unwrap();
    bench.mirror.sync_now(Trigger::Focus);
    assert_eq!(bench.copy("b.txt").as_deref(), Some("new\n"));
    let finished = checkpoints.finish(&created.checkpoint).unwrap();

    let restored = checkpoints
        .restore(&finished, &ide_git::RestoreOptions::default())
        .unwrap();
    let ide_git::Restore::Restored(done) = restored else {
        panic!("{restored:?}")
    };
    assert_eq!(done.removed, vec![PathBuf::from("b.txt")]);
    assert_eq!(done.buffers, vec![(PathBuf::from("a.txt"), b"unsaved".to_vec())]);
    assert!(!bench.server.join("b.txt").exists());
    assert_eq!(
        bench.copy("a.txt").as_deref(),
        Some(original.as_str()),
        "the copy followed"
    );
    assert_eq!(bench.copy("b.txt"), None, "the copy followed");
    let refs = bench.sh(
        &bench.server,
        "git for-each-ref --format='%(refname)' refs/ide-checkpoints",
    );
    assert_eq!(refs.lines().count(), 2, "{refs}");
    let left = bench.sh(&bench.server, "ls -a .git | grep -c '^ide-checkpoint-index' || true");
    assert_eq!(left.trim(), "0", "no scratch index is left there");
    assert_eq!(bench.sh(&bench.server, "git status --porcelain"), "");
}

#[test]
fn the_trace_comes_back_after_its_marker() {
    let (stderr, trace) = split_trace(
        b"hook said\n\n\x1ek trace\n{\"event\":1}\n".to_vec(),
        "\x1ek trace",
        true,
    );
    assert_eq!(stderr, b"hook said\n");
    assert_eq!(trace.as_deref(), Some(&b"{\"event\":1}\n"[..]));
    let (stderr, trace) = split_trace(b"plain".to_vec(), "m", false);
    assert_eq!((stderr, trace), (b"plain".to_vec(), None));
}
