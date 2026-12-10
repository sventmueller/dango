//! The connection against a real sshd in a Linux container (P5c): a password asked through the askpass helper, an
//! unknown host key confirmed, the programs found there, a command run there, the same through bash, fish and BusyBox's
//! ash as login shells, 13 sessions where the server takes ten on a connection, and the end once the container stops.
//! Needs Docker and the network for the image; runs only with `TAPA_SSHD_TESTS=1`.
#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_remote::{Connection, State, Target};

const IMAGE: &str = "tapa-sshd-test";
const DOCKERFILE: &str = "FROM alpine:3.20
RUN apk add --no-cache openssh bash fish git python3 py3-pytest py3-pip nodejs go delve lldb cargo rust \\
 && pip install --no-cache-dir --break-system-packages debugpy \\
 && ssh-keygen -A \\
 && adduser -D -s /bin/bash tapa \\
 && echo 'tapa:secret' | chpasswd \\
 && for s in fish ash; do adduser -D -s $(command -v $s) $s && echo $s:secret | chpasswd; done \\
 && for u in tapa fish ash; do mkdir -p /home/$u/project/sub \\
   && printf '# project\\n\\nA file of the remote self-test.\\n' > /home/$u/project/README.md \\
   && git -C /home/$u/project init -q -b main && git -C /home/$u/project add README.md \\
   && git -C /home/$u/project -c user.name=image -c user.email=image@invalid commit -q -m first \\
   && git clone -q --bare /home/$u/project /home/$u/remote.git \\
   && git -C /home/$u/project remote add origin /home/$u/remote.git \\
   && chown -R $u /home/$u; done \\
 && sed -i 's/^#\\?PasswordAuthentication.*/PasswordAuthentication yes/' /etc/ssh/sshd_config
EXPOSE 22
RUN printf 'MaxSessions 10\\nPerSourceMaxStartups 5\\nAllowTcpForwarding yes\\n' > /etc/ssh/sshd_config.d/limits.conf
CMD [\"/usr/sbin/sshd\", \"-D\", \"-e\"]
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

fn wait_for(connection: &Connection, states: &Mutex<Vec<State>>, done: impl Fn(&State) -> bool) -> State {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let state = connection.state();
        if done(&state) || Instant::now() > deadline {
            let _ = states;
            return state;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn askpass_script(dir: &Path) -> PathBuf {
    let script = dir.join("askpass");
    std::fs::write(
        &script,
        "#!/bin/sh\necho \"$1\" >>\"$(dirname \"$0\")/asked\"\ncase \"$1\" in *yes/no*) echo yes;; *assword*) echo secret;; *) exit 1;; esac\n",
    )
    .expect("the askpass script is written");
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("the askpass script runs");
    script
}

fn runs_there(connection: &Connection) {
    let probe = connection.probe(&["bash", "no-such-program"]);
    assert_eq!(probe.installed, ["bash"]);
    assert_eq!(probe.home.as_deref(), Some("/home/tapa"));
    let mut local = Command::new("/usr/local/bin/sh");
    local
        .args(["-c", "printf '%s|%s' \"$PWD\" \"$KEPT\""])
        .env("KEPT", "it's")
        .env("DROPPED", "x");
    let output = connection
        .wrap(&local, &["KEPT"])
        .stdin(std::process::Stdio::null())
        .output()
        .expect("ssh runs");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "/home/tapa/project|it's");
}

/// The app's executable for the stand-ins: this test program, whose test `app` runs the stand-in mode.
fn app_script(dir: &Path) -> PathBuf {
    let script = dir.join("app");
    let tests = std::env::current_exe().expect("the test's files and programs are there");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nshift\nTERM_REMOTE_TEST_APP=$(printf '%s\\037' \"$@\") exec '{}' --exact app --nocapture\n",
            tests.display()
        ),
    )
    .expect("the test's files and programs are there");
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("the test's files and programs are there");
    script
}

#[test]
fn app() {
    let Ok(args) = std::env::var("TERM_REMOTE_TEST_APP") else {
        return;
    };
    let args: Vec<String> = args.split_terminator('\u{1f}').map(str::to_string).collect();
    std::process::exit(ide_remote::stand_in::run(&args));
}

/// What the stand-in of `sh`, started in the workspace's subfolder, prints as its folder there.
fn in_subfolder(connection: &Connection, bin: &Path, app: &Path, base: &Path) -> String {
    ide_remote::stand_in::write(bin, app, &connection.forward(), &["sh".into()])
        .expect("the test's files and programs are there");
    let output = sh(bin, base, "echo \"at:$PWD\"")
        .output()
        .expect("the test's files and programs are there");
    let shown = String::from_utf8_lossy(&output.stdout).into_owned();
    let found = shown.lines().find_map(|line| line.split("at:").nth(1));
    found.unwrap_or_else(|| panic!("{output:?}")).to_string()
}

fn sh(bin: &Path, base: &Path, script: &str) -> Command {
    let mut command = Command::new(bin.join("sh"));
    command
        .args(["-c", script])
        .current_dir(base.join("sub"))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    command
}

/// The server takes ten sessions on a connection; three of 13 wait for a further master, which asks for the password
/// once more, and no session opens a connection of its own.
fn thirteen_at_once(connection: &Connection, bin: &Path, app: &Path, base: &Path) {
    ide_remote::stand_in::write(bin, app, &connection.forward(), &["sh".into()])
        .expect("the test's files and programs are there");
    let running: Vec<_> = (0..13)
        .map(|_| {
            sh(bin, base, "sleep 8; echo at:done")
                .spawn()
                .expect("the test's files and programs are there")
        })
        .collect();
    for child in running {
        let output = child
            .wait_with_output()
            .expect("the test's files and programs are there");
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("at:done"),
            "{output:?}"
        );
    }
    let asked = std::fs::read_to_string(bin.with_file_name("asked")).expect("the test's files and programs are there");
    let passwords = asked.lines().filter(|line| line.contains("password")).count();
    assert_eq!(passwords, 4, "three workspaces and one further master: {asked}");
    assert_eq!(connection.state(), State::Connected);
}

#[test]
fn a_workspace_connects_runs_there_and_notices_the_end() {
    if std::env::var_os("TAPA_SSHD_TESTS").is_none() {
        eprintln!("skipped: set TAPA_SSHD_TESTS=1 to run against a container");
        return;
    }
    let dir = std::env::temp_dir().join(format!("tapa-sshd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Dockerfile"), DOCKERFILE).unwrap();
    docker(&["build", "-q", "-t", IMAGE, &dir.to_string_lossy()]).expect("the image builds");
    let container = Container(docker(&["run", "-d", "-p", "127.0.0.1::22", IMAGE]).expect("the container starts"));
    let port: u16 = docker(&["port", &container.0, "22"])
        .and_then(|mapped| mapped.lines().next()?.rsplit(':').next()?.parse().ok())
        .expect("a port");
    std::thread::sleep(Duration::from_secs(1));
    let config = dir.join("config");
    std::fs::write(
        &config,
        format!(
            "Host *\n  UserKnownHostsFile {}\n  StrictHostKeyChecking ask\n  PubkeyAuthentication no\n  PreferredAuthentications password\n",
            dir.join("known_hosts").display()
        ),
    )
    .unwrap();
    let askpass = askpass_script(&dir);
    let base = dir.join("base");
    std::fs::create_dir_all(base.join("sub")).unwrap();
    let connect = |user: &str| {
        let target = Target {
            host: "127.0.0.1".into(),
            port: Some(port),
            user: Some(user.into()),
            folder: "project".into(),
        };
        Connection::with_options(
            target,
            dir.join(user),
            vec![
                ("SSH_ASKPASS".into(), askpass.to_string_lossy().into_owned()),
                ("SSH_ASKPASS_REQUIRE".into(), "force".into()),
            ],
            vec!["-F".into(), config.to_string_lossy().into_owned()],
            Some(base.clone()),
        )
    };
    let connection = connect("tapa");
    let states = Arc::new(Mutex::new(Vec::new()));
    let heard = states.clone();
    connection.open(move |state| heard.lock().unwrap().push(state.clone()));
    let state = wait_for(&connection, &states, |state| !matches!(state, State::Connecting));
    assert_eq!(state, State::Connected, "{:?}", states.lock().unwrap());
    let asked = std::fs::read_to_string(dir.join("asked")).unwrap();
    assert!(asked.contains("yes/no"), "the unknown host key was asked: {asked}");
    assert!(asked.contains("password"), "{asked}");

    runs_there(&connection);
    let wrote = connection
        .command("mkdir -p ~/.claude/projects/-home-tapa-project && echo '{}' > ~/.claude/projects/-home-tapa-project/abc-123.jsonl")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(wrote.status.success(), "{}", String::from_utf8_lossy(&wrote.stderr));
    let forward = connection.forward();
    let transcript = ide_remote::claude_transcript_through(&forward, "abc-123").unwrap();
    assert_eq!(transcript.as_deref(), Some(&b"{}\n"[..]));
    assert_eq!(
        ide_remote::claude_transcript_through(&forward, "missing-1").unwrap(),
        None
    );

    let app = app_script(&dir);
    for user in ["fish", "ash"] {
        let other = connect(user);
        other.open(|_| {});
        let state = wait_for(&other, &states, |state| !matches!(state, State::Connecting));
        assert_eq!(state, State::Connected, "{user}");
        assert_eq!(other.probe(&["sh"]).home, Some(format!("/home/{user}")));
        assert_eq!(
            in_subfolder(&other, &dir.join(format!("bin-{user}")), &app, &base),
            format!("/home/{user}/project/sub")
        );
        other.close();
        assert!(!dir.join(user).exists());
    }
    assert_eq!(
        in_subfolder(&connection, &dir.join("bin-tapa"), &app, &base),
        "/home/tapa/project/sub"
    );
    thirteen_at_once(&connection, &dir.join("bin-tapa"), &app, &base);

    docker(&["stop", "-t", "0", &container.0]);
    let state = wait_for(&connection, &states, |state| matches!(state, State::Disconnected(_)));
    assert!(matches!(state, State::Disconnected(_)), "{state:?}");
    assert!(
        ide_remote::claude_transcript_through(&forward, "abc-123").is_err(),
        "a closed connection is an error, which a waiting tab tries again"
    );
    connection.close();
    let _ = std::fs::remove_dir_all(&dir);
}
