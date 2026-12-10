//! The copy against a real sshd in a Linux container (stage 2 of docs/phase-16.md): the first copy, a change there, a
//! name collision that a Mac cannot hold, a secret and an ignored folder left out and a link that points outside kept
//! as a link, through bash, fish and BusyBox's ash as login shells, with BusyBox's `find`, `stat` and `tar`; then
//! (stage 3) a save there that keeps the file's mode, one refused after a change there, and files and folders made,
//! renamed and deleted there, with BusyBox's `sha256sum`, `cp`, `ln` and `mv`; then (stage 4) git there once the user let
//! it run: status, a staged hunk, a commit, a push to a bare repository, and no hook in an untrusted repository; then
//! (stage 7a) a checkpoint there before a turn and its rewind, with BusyBox's `mktemp`, `xargs -0` and `wc`. Needs
//! Docker and the network for the image; runs only with `TAPA_SSHD_TESTS=1`.
#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_core::LockIgnoringPoison;
use ide_git::{CommitOptions, DiffSource, Git, Policy, PushOptions, StatusOptions};
use ide_mirror::{Mirror, Report, Trigger, WriteError, checksum};
use ide_remote::{Connection, State, Target};

const IMAGE: &str = "ide-mirror-sshd-test";
const DOCKERFILE: &str = "FROM alpine:3.20
RUN apk add --no-cache openssh bash fish git \\
 && ssh-keygen -A \\
 && for s in bash fish ash; do adduser -D -s $(command -v $s) u$s && echo u$s:secret | chpasswd; done \\
 && sed -i 's/^#\\?PasswordAuthentication.*/PasswordAuthentication yes/' /etc/ssh/sshd_config
COPY project.sh /project.sh
RUN for s in bash fish ash; do su u$s -c 'sh /project.sh'; done
EXPOSE 22
CMD [\"/usr/sbin/sshd\", \"-D\", \"-e\"]
";

/// The project each user has in `~/project`.
const PROJECT: &str = "set -e
mkdir -p ~/project/src ~/project/node_modules/zod ~/project/target
cd ~/project
printf 'fn main() {}\\n' > src/main.rs
printf 'lower\\n' > readme.md
printf 'upper\\n' > README.md
printf 'TOKEN=x\\n' > .env
printf 'target/\\nnode_modules/\\n' > .gitignore
printf 'built\\n' > target/out
printf '{\"name\":\"zod\"}\\n' > node_modules/zod/package.json
printf 'export {}\\n' > node_modules/zod/index.js
printf 'export type T = 1;\\n' > node_modules/zod/index.d.ts
ln -s src/main.rs inside
ln -s /etc/hostname outside
chmod 755 src/main.rs
";

fn docker(args: &[&str]) -> Option<String> {
    let output = Command::new("docker").args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

struct Container(String);

impl Drop for Container {
    fn drop(&mut self) {
        let _ = docker(&["rm", "-f", &self.0]);
    }
}

fn askpass_script(dir: &Path) -> PathBuf {
    let script = dir.join("askpass");
    std::fs::write(
        &script,
        "#!/bin/sh\ncase \"$1\" in *yes/no*) echo yes;; *assword*) echo secret;; *) exit 1;; esac\n",
    )
    .expect("the askpass script is written");
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("the askpass script runs");
    script
}

/// The connection of `user` to the container on `port`, open.
fn connect(dir: &Path, port: u16, user: &str) -> Arc<Connection> {
    let target = Target {
        host: "127.0.0.1".into(),
        port: Some(port),
        user: Some(user.into()),
        folder: "project".into(),
    };
    let connection = Connection::with_options(
        target,
        dir.join(user),
        vec![
            ("SSH_ASKPASS".into(), askpass_script(dir).to_string_lossy().into_owned()),
            ("SSH_ASKPASS_REQUIRE".into(), "force".into()),
        ],
        vec!["-F".into(), dir.join("config").to_string_lossy().into_owned()],
        None,
    );
    connection.open(|_| {});
    let deadline = Instant::now() + Duration::from_secs(30);
    while connection.state() == State::Connecting && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(connection.state(), State::Connected, "{user}");
    connection
}

/// The copy of `user`'s project below `dir`, and what it reports.
fn mirror(dir: &Path, connection: &Connection, user: &str) -> (Mirror, PathBuf, Arc<Mutex<Vec<Report>>>) {
    let root = dir.join(format!("copy-{user}")).join("project");
    ide_mirror::prepare(&root).expect("the copy's folder is made");
    let reports = Arc::new(Mutex::new(Vec::new()));
    let heard = reports.clone();
    let transport = Arc::new(ide_mirror::ssh::Ssh::new(connection.forward()));
    let mirror = Mirror::new(root.clone(), "project".into(), transport, move |report| {
        heard.lock_ignoring_poison().push(report);
    });
    (mirror, root, reports)
}

fn taken(reports: &Mutex<Vec<Report>>) -> Vec<Report> {
    std::mem::take(&mut *reports.lock_ignoring_poison())
}

/// The first copy of `user`'s project, a change there and the folder there looked at anew.
fn copies(dir: &Path, port: u16, user: &str) {
    let connection = connect(dir, port, user);
    let (mirror, root, reports) = mirror(dir, &connection, user);
    mirror.sync_now(Trigger::Connected);
    let first = taken(&reports);
    assert!(
        first.iter().any(|report| matches!(report, Report::Synced { .. })),
        "{user}: {first:?}"
    );
    assert!(
        first.contains(&Report::Collisions(vec!["README.md".into(), "readme.md".into()])),
        "{user}: {first:?}"
    );
    let read = |path: &str| std::fs::read_to_string(root.join(path)).ok();
    assert_eq!(read("src/main.rs").as_deref(), Some("fn main() {}\n"), "{user}");
    assert_eq!(
        read("node_modules/zod/package.json").as_deref(),
        Some("{\"name\":\"zod\"}\n")
    );
    assert!(
        read("node_modules/zod/index.d.ts").is_some(),
        "{user}: the types of a package come along"
    );
    for left in [
        ".env",
        "README.md",
        "readme.md",
        "target/out",
        "node_modules/zod/index.js",
    ] {
        assert!(read(left).is_none(), "{user}: {left} stays out");
    }
    assert_eq!(
        std::fs::read_link(root.join("inside")).ok(),
        Some(PathBuf::from("src/main.rs")),
        "{user}"
    );
    assert!(!root.join("outside").exists(), "{user}: a link outside stays out");
    let mode = mirror.mode_there(&root.join("src/main.rs"));
    assert_eq!(mode.map(|mode| mode & 0o777), Some(0o755), "{user}");
    assert_eq!(
        ide_core::copy_mark::mode(&root.join("src/main.rs")),
        Some(0o755),
        "{user}"
    );

    let wrote = connection
        .command("printf 'fn b() {}\\n' > ~/project/src/b.rs && rm ~/project/src/main.rs")
        .stdin(std::process::Stdio::null())
        .output()
        .expect("ssh runs");
    assert!(wrote.status.success(), "{}", String::from_utf8_lossy(&wrote.stderr));
    mirror.sync_now(Trigger::CommandEnd);
    let second = taken(&reports);
    let (added, gone) = (root.join("src/b.rs"), root.join("src/main.rs"));
    assert!(
        second.iter().any(|report| matches!(
            report,
            Report::Synced { files, rescan: false } if files.contains(&added) && files.contains(&gone)
        )),
        "{user}: {second:?}"
    );
    assert_eq!(read("src/b.rs").as_deref(), Some("fn b() {}\n"), "{user}");
    assert!(read("src/main.rs").is_none(), "{user}");
    mirror.fetch(&root.join(".env")).expect("a secret comes on request");
    assert_eq!(read(".env").as_deref(), Some("TOKEN=x\n"), "{user}");

    mirror.close();
    connection.close();
}

/// What `command` prints there, run by `user`'s login shell in the project.
fn there(connection: &Connection, command: &str) -> String {
    let output = connection
        .command(&format!("cd ~/project && {command}"))
        .stdin(std::process::Stdio::null())
        .output()
        .expect("ssh runs");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// Saves, makes, renames and deletes files of `user`'s project there through the copy, after `copies` changed it.
fn writes(dir: &Path, port: u16, user: &str) {
    let connection = connect(dir, port, user);
    let (mirror, root, _reports) = mirror(dir, &connection, user);
    mirror.sync_now(Trigger::Connected);
    let file = root.join("src/b.rs");
    let read = |path: &str| std::fs::read_to_string(root.join(path)).ok();
    there(&connection, "chmod 750 src/b.rs");
    mirror
        .write(&file, b"fn b() { saved(); }\n", Some(&checksum(b"fn b() {}\n")))
        .unwrap_or_else(|error| panic!("{user}: {error:?}"));
    assert_eq!(there(&connection, "cat src/b.rs"), "fn b() { saved(); }", "{user}");
    assert_eq!(
        there(&connection, "stat -c %a src/b.rs"),
        "750",
        "{user}: the mode there stays"
    );
    assert_eq!(
        there(&connection, "ls -a src | grep -c tmp || true"),
        "0",
        "{user}: no temporary file stays"
    );
    assert_eq!(read("src/b.rs").as_deref(), Some("fn b() { saved(); }\n"), "{user}");

    there(&connection, "printf 'theirs\\n' > src/b.rs");
    let refused = mirror.write(&file, b"mine\n", Some(&checksum(b"fn b() { saved(); }\n")));
    assert!(matches!(refused, Err(WriteError::Changed)), "{user}: {refused:?}");
    assert_eq!(
        there(&connection, "cat src/b.rs"),
        "theirs",
        "{user}: a change there stays"
    );
    assert_eq!(
        mirror
            .checksum_there(&file)
            .unwrap_or_else(|error| panic!("{user}: {error}")),
        Some(checksum(b"theirs\n")),
        "{user}"
    );

    mirror
        .create(&root.join("docs"), None)
        .unwrap_or_else(|error| panic!("{user}: {error}"));
    mirror
        .create(&root.join("docs/new.md"), Some(b"# new\n"))
        .unwrap_or_else(|error| panic!("{user}: {error}"));
    assert_eq!(there(&connection, "cat docs/new.md"), "# new", "{user}");
    let again = mirror.create(&root.join("docs/new.md"), Some(b""));
    assert_eq!(
        again.map_err(|error| error.kind()),
        Err(std::io::ErrorKind::AlreadyExists),
        "{user}"
    );
    mirror
        .rename(&root.join("docs"), &root.join("notes"))
        .unwrap_or_else(|error| panic!("{user}: {error}"));
    assert_eq!(there(&connection, "cat notes/new.md"), "# new", "{user}");
    assert_eq!(read("notes/new.md").as_deref(), Some("# new\n"), "{user}");
    assert!(read("docs/new.md").is_none(), "{user}");
    mirror
        .delete(&root.join("notes"))
        .unwrap_or_else(|error| panic!("{user}: {error}"));
    assert_eq!(
        there(&connection, "test -e notes && echo there || echo gone"),
        "gone",
        "{user}"
    );
    assert!(!root.join("notes").exists(), "{user}");

    mirror.close();
    connection.close();
}

/// Git there for `user`'s project, after `writes`: nothing before the user's yes, then status, a staged hunk, a commit
/// and a push to a bare repository, and an untrusted repository that runs no hook.
fn gits(dir: &Path, port: u16, user: &str) {
    let connection = connect(dir, port, user);
    there(
        &connection,
        "git init -q -b main && git config user.name T && git config user.email t@example.invalid \
         && git add src .gitignore && git commit -qm first && git init -q --bare ~/remote.git \
         && git remote add origin ~/remote.git && git push -q -u origin main 2>/dev/null; git rev-parse HEAD",
    );
    let (mirror, root, reports) = mirror(dir, &connection, user);
    mirror.sync_now(Trigger::Connected);
    assert!(taken(&reports).contains(&Report::RunsThere(false)), "{user}");
    let git = Git::new(ide_process::Supervisor::global(), std::env::vars().collect()).there(mirror.git_server());
    assert!(
        git.discover(&root, Policy::Trusted).is_err(),
        "{user}: no git before the yes"
    );
    mirror.allow_running();
    mirror.wait();
    assert_eq!(mirror.runs_there(), Some(true), "{user}");
    let repository = git
        .discover(&root, Policy::Trusted)
        .unwrap_or_else(|error| panic!("{user}: {error}"));
    there(
        &connection,
        "printf 'one\\n' >> src/b.rs && printf 'new\\n' > src/c.rs && git add -N src/c.rs",
    );
    let status = repository
        .status(StatusOptions::default())
        .unwrap_or_else(|error| panic!("{user}: {error}"));
    // The files of the earlier steps stay untracked beside the repository's.
    let tracked = status
        .entries
        .iter()
        .filter(|entry| entry.kind != ide_git::EntryKind::Untracked)
        .count();
    assert_eq!(tracked, 2, "{user}: {status:?}");
    let entry = status
        .entries
        .iter()
        .find(|entry| entry.path == Path::new("src/b.rs"))
        .unwrap_or_else(|| panic!("{user}: {status:?}"));
    let diff = repository
        .diff_entry(entry, DiffSource::Unstaged)
        .unwrap_or_else(|error| panic!("{user}: {error}"))
        .unwrap_or_else(|| panic!("{user}: no diff"));
    repository
        .stage_hunks(&diff, &[0])
        .unwrap_or_else(|error| panic!("{user}: {error}"));
    let id = repository
        .commit("from the copy", CommitOptions::default())
        .unwrap_or_else(|error| panic!("{user}: {error}"));
    repository
        .push(&PushOptions::default(), &mut |_| {}, &ide_git::Cancel::new())
        .unwrap_or_else(|error| panic!("{user}: {error}"));
    assert_eq!(
        there(&connection, "git -C ~/remote.git rev-parse main"),
        id.to_string(),
        "{user}"
    );
    repository.discard(&["src/c.rs"]).ok();

    there(
        &connection,
        "printf '#!/bin/sh\\ntouch ~/hook-ran\\n' > .git/hooks/pre-commit && chmod +x .git/hooks/pre-commit \
         && printf 'two\\n' >> src/b.rs",
    );
    let untrusted = git
        .discover(&root, Policy::Untrusted)
        .unwrap_or_else(|error| panic!("{user}: {error}"));
    untrusted
        .stage(&["src/b.rs"])
        .unwrap_or_else(|error| panic!("{user}: {error}"));
    untrusted
        .commit("no hooks", CommitOptions::default())
        .unwrap_or_else(|error| panic!("{user}: {error}"));
    assert_eq!(
        there(&connection, "test -e ~/hook-ran && echo ran || echo none"),
        "none",
        "{user}"
    );

    mirror.close();
    connection.close();
}

/// A checkpoint of `user`'s project there before a turn, the turn's changes there, and the rewind, which sets the
/// files there back, removes the turn's new file and has the copy follow before it returns; after `gits`.
fn checkpoints(dir: &Path, port: u16, user: &str) {
    let connection = connect(dir, port, user);
    // The first step removed it there, and the Git step left one marked to add, a mark no checkpoint keeps.
    there(
        &connection,
        "printf 'fn main() {}\\n' > src/main.rs && git reset -q -- src/c.rs && rm -f src/c.rs",
    );
    let (mirror, root, _) = mirror(dir, &connection, user);
    mirror.sync_now(Trigger::Connected);
    mirror.allow_running();
    mirror.wait();
    let git = Git::new(ide_process::Supervisor::global(), std::env::vars().collect()).there(mirror.git_server());
    let checkpoints = ide_git::Checkpoints::open(&git, &root).unwrap_or_else(|error| panic!("{user}: {error}"));
    assert!(checkpoints.in_repository(), "{user}");
    let before = there(&connection, "cat src/main.rs");
    let status = there(&connection, "git status --porcelain | cksum");
    let thread = ide_git::CheckpointThread::new("container").unwrap_or_else(|error| panic!("{error}"));
    let buffers = [(root.join("src/main.rs"), b"unsaved".to_vec())];
    let created = checkpoints
        .create(&thread, "prompt", &buffers)
        .unwrap_or_else(|error| panic!("{user}: {error}"));
    there(
        &connection,
        "printf 'changed by the agent\n' > src/main.rs && printf 'x\n' > src/agent.rs",
    );
    mirror.sync_now(Trigger::Focus);
    let finished = checkpoints
        .finish(&created.checkpoint)
        .unwrap_or_else(|error| panic!("{user}: {error}"));
    let restored = checkpoints
        .restore(&finished, &ide_git::RestoreOptions::default())
        .unwrap_or_else(|error| panic!("{user}: {error}"));
    let ide_git::Restore::Restored(done) = restored else {
        panic!("{user}: {restored:?}")
    };
    assert_eq!(done.removed, vec![PathBuf::from("src/agent.rs")], "{user}");
    assert_eq!(
        done.buffers,
        vec![(PathBuf::from("src/main.rs"), b"unsaved".to_vec())],
        "{user}"
    );
    assert_eq!(there(&connection, "cat src/main.rs"), before, "{user}");
    assert_eq!(
        there(&connection, "test -e src/agent.rs && echo kept || echo gone"),
        "gone",
        "{user}"
    );
    let here = std::fs::read_to_string(root.join("src/main.rs")).unwrap_or_default();
    assert_eq!(here.trim_end(), before, "{user}: the copy followed");
    assert!(!root.join("src/agent.rs").exists(), "{user}: the copy followed");
    assert_eq!(there(&connection, "git status --porcelain | cksum"), status, "{user}");
    assert_eq!(
        checkpoints
            .delete_thread(&thread)
            .unwrap_or_else(|error| panic!("{user}: {error}")),
        2,
        "{user}"
    );
    assert_eq!(
        there(
            &connection,
            "git for-each-ref refs/ide-checkpoints | wc -l; ls -a .git | grep -c '^ide-checkpoint-index'; true"
        )
        .split_whitespace()
        .collect::<Vec<_>>(),
        ["0", "0"],
        "{user}: no ref and no scratch index left there"
    );

    mirror.close();
    connection.close();
}

#[test]
fn the_copy_follows_a_linux_server_through_bash_fish_and_ash() {
    if std::env::var_os("TAPA_SSHD_TESTS").is_none() {
        eprintln!("skipped: set TAPA_SSHD_TESTS=1 to run against a container");
        return;
    }
    let dir = std::env::temp_dir().join(format!("ide-mirror-sshd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Dockerfile"), DOCKERFILE).unwrap();
    std::fs::write(dir.join("project.sh"), PROJECT).unwrap();
    docker(&["build", "-q", "-t", IMAGE, &dir.to_string_lossy()]).expect("the image builds");
    let container = Container(docker(&["run", "-d", "-p", "127.0.0.1::22", IMAGE]).expect("the container starts"));
    let port: u16 = docker(&["port", &container.0, "22"])
        .and_then(|mapped| mapped.lines().next()?.rsplit(':').next()?.parse().ok())
        .expect("a port");
    std::thread::sleep(Duration::from_secs(1));
    std::fs::write(
        dir.join("config"),
        format!(
            "Host *\n  UserKnownHostsFile {}\n  StrictHostKeyChecking ask\n  PubkeyAuthentication no\n  PreferredAuthentications password\n",
            dir.join("known_hosts").display()
        ),
    )
    .unwrap();
    for user in ["ubash", "ufish", "uash"] {
        copies(&dir, port, user);
        writes(&dir, port, user);
        gits(&dir, port, user);
        checkpoints(&dir, port, user);
    }
    for user in ["ubash", "ufish", "uash"] {
        let _ = ide_mirror::remove(&dir.join(format!("copy-{user}")));
    }
    let _ = std::fs::remove_dir_all(&dir);
}
