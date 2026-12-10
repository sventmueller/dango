//! A remote workspace's tools against a real sshd in a Linux container (stage 6 of docs/phase-16.md): a run there with
//! its files, environment, followed results and exit code, its end with the session's input together with its
//! children, and a port of the server's loopback forwarded to this Mac's 127.0.0.1 only, through bash, fish and
//! BusyBox's ash as login shells, with BusyBox's `setsid`, `wc`, `tail` and `head`. Needs Docker and the network for
//! the image; runs only with `TAPA_SSHD_TESTS=1`.
#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_mirror::{Mirror, Start, Trigger};
use ide_process::{Ending, Kind, Supervisor};
use ide_remote::{Connection, State, Target};

const IMAGE: &str = "ide-mirror-tools-sshd-test";
const DOCKERFILE: &str = "FROM alpine:3.20
RUN apk add --no-cache openssh bash fish python3 \\
 && ssh-keygen -A \\
 && for s in bash fish ash; do adduser -D -s $(command -v $s) u$s && echo u$s:secret | chpasswd \\
   && mkdir -p /home/u$s/project/www && echo tools-ok > /home/u$s/project/www/marker.txt \\
   && chown -R u$s /home/u$s; done \\
 && sed -i 's/^#\\?PasswordAuthentication.*/PasswordAuthentication yes/' /etc/ssh/sshd_config \\
 && sed -i 's/^#\\?AllowTcpForwarding.*/AllowTcpForwarding yes/' /etc/ssh/sshd_config
EXPOSE 22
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

/// What `command` prints in `user`'s project there.
fn there(connection: &Connection, command: &str) -> String {
    let output = connection
        .command(&format!("cd ~/project && {command}"))
        .stdin(std::process::Stdio::null())
        .output()
        .expect("ssh runs");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn read_all(mut pipe: impl Read) -> String {
    let mut text = String::new();
    let _ = pipe.read_to_string(&mut text);
    text
}

/// The copy of `user`'s project, which may run programs there.
fn allowed(dir: &Path, connection: &Connection, user: &str) -> (Mirror, PathBuf) {
    let root = dir.join(format!("copy-{user}")).join("project");
    ide_mirror::prepare(&root).expect("the copy's folder is made");
    let transport = Arc::new(ide_mirror::ssh::Ssh::new(connection.forward()));
    let mirror = Mirror::new(root.clone(), "project".into(), transport, |_| {});
    mirror.sync_now(Trigger::Connected);
    mirror.allow_running();
    mirror.wait();
    assert_eq!(mirror.runs_there(), Some(true), "{user}");
    (mirror, root)
}

fn start(root: &Path, program: &str, args: &[&str]) -> Start {
    Start {
        dir: root.to_path_buf(),
        program: program.into(),
        args: args.iter().map(|arg| (*arg).to_string()).collect(),
        ..Start::default()
    }
}

/// A run there streams its output and followed results back and ends with its code; its folder goes.
fn runs(mirror: &Mirror, root: &Path, connection: &Connection, user: &str) {
    let scratch = mirror.scratch_there();
    let results = format!("{scratch}/results.jsonl");
    let mut run = start(
        root,
        "/bin/sh",
        &[
            "-c",
            "cat \"$PLUGIN\"; echo \" $GREETING in $(pwd)\"; echo oops >&2;\
             printf 'one\\n' >>\"$RESULTS\"; sleep 0.5; printf 'two\\n' >>\"$RESULTS\"; exit 3",
        ],
    );
    run.env = vec![
        ("GREETING".into(), "hello".into()),
        ("RESULTS".into(), results.clone()),
        ("PLUGIN".into(), format!("{scratch}/plugin.txt")),
    ];
    run.files = vec![
        (format!("{scratch}/plugin.txt"), "it's written first".into()),
        (results.clone(), String::new()),
    ];
    run.follow = Some(results);
    run.scratch = Some(scratch.clone());
    let started = mirror.start_there(&run, Kind::Test, "a run").expect(user);
    let errors = std::thread::spawn(move || read_all(started.stderr));
    let output = read_all(started.stdout);
    let ending = Supervisor::global().wait(started.id, Duration::from_secs(30));
    drop(started.stdin);
    assert_eq!(ending, Some(Ending::Code(3)), "{user}");
    let home = there(connection, "pwd");
    assert_eq!(output, format!("it's written first hello in {home}\noops\n"), "{user}");
    assert_eq!(
        errors.join().expect("the results are read"),
        "one\ntwo\n",
        "{user}: the followed file comes back whole"
    );
    assert_eq!(
        there(connection, &format!("test -e {scratch} && echo kept || echo gone")),
        "gone",
        "{user}"
    );
}

/// Dropping the session's input ends the program there with its children.
fn stops(mirror: &Mirror, root: &Path, connection: &Connection, user: &str) {
    let endless = start(
        root,
        "/bin/sh",
        &["-c", "sleep 300 & echo $! > pids; echo $$ >> pids; wait"],
    );
    let started = mirror.start_there(&endless, Kind::Tool, "endless").expect(user);
    let deadline = Instant::now() + Duration::from_secs(20);
    while there(connection, "wc -l < pids 2>/dev/null || echo 0") != "2" {
        assert!(Instant::now() < deadline, "{user}: the program started");
        std::thread::sleep(Duration::from_millis(200));
    }
    drop(started.stdin);
    let ending = Supervisor::global().wait(started.id, Duration::from_secs(30));
    assert!(
        ending.is_some_and(|ending| ending != Ending::Code(0)),
        "{user}: {ending:?}"
    );
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        there(
            connection,
            "for p in $(cat pids); do kill -0 $p 2>/dev/null && echo $p; done; rm -f pids"
        ),
        "",
        "{user}: nothing of the program runs there"
    );
}

/// Whether this Mac's `address` answers on `port` with the marker page.
fn page(address: Ipv4Addr, port: u16) -> Option<String> {
    let mut stream = TcpStream::connect_timeout(&SocketAddr::from((address, port)), Duration::from_secs(2)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    stream.write_all(b"GET /marker.txt HTTP/1.0\r\n\r\n").ok()?;
    Some(read_all(stream))
}

/// A page the server serves on its loopback comes through a port of this Mac's loopback, and no other address.
fn forwards(mirror: &Mirror, root: &Path, connection: &Connection, user: &str, port: u16) {
    let serve = start(
        root,
        "python3",
        &[
            "-m",
            "http.server",
            &port.to_string(),
            "--bind",
            "127.0.0.1",
            "--directory",
            "www",
        ],
    );
    let server = mirror.start_there(&serve, Kind::Tool, "http.server").expect(user);
    let local = mirror
        .forward_port(port)
        .unwrap_or_else(|error| panic!("{user}: {error}"));
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut got = None;
    while got.is_none() && Instant::now() < deadline {
        got = page(Ipv4Addr::LOCALHOST, local).filter(|text| text.contains("tools-ok"));
        std::thread::sleep(Duration::from_millis(300));
    }
    assert!(got.is_some(), "{user}: the page comes through port {local}");
    let outside = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|socket| socket.connect(("192.0.2.1", 9)).map(|()| socket))
        .and_then(|socket| socket.local_addr())
        .ok()
        .and_then(|address| match address.ip() {
            std::net::IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
            _ => None,
        });
    if let Some(ip) = outside {
        assert!(
            TcpStream::connect_timeout(&SocketAddr::from((ip, local)), Duration::from_secs(1)).is_err(),
            "{user}: {ip} reaches the forward"
        );
    }
    mirror
        .unforward_port(local, port)
        .unwrap_or_else(|error| panic!("{user}: {error}"));
    assert!(page(Ipv4Addr::LOCALHOST, local).is_none(), "{user}: the forward ended");
    drop(server.stdin);
    assert!(
        Supervisor::global().wait(server.id, Duration::from_secs(30)).is_some(),
        "{user}"
    );
    assert_eq!(
        there(
            connection,
            &format!(
                "python3 -c \"import socket;s=socket.socket();print('open' if s.connect_ex(('127.0.0.1',{port}))==0 else 'closed')\""
            )
        ),
        "closed",
        "{user}: the page's server ended there"
    );
}

#[test]
fn tools_run_on_a_linux_server_through_bash_fish_and_ash() {
    if std::env::var_os("TAPA_SSHD_TESTS").is_none() {
        eprintln!("skipped: set TAPA_SSHD_TESTS=1 to run against a container");
        return;
    }
    let dir = std::env::temp_dir().join(format!("ide-mirror-tools-sshd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Dockerfile"), DOCKERFILE).unwrap();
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
    for (n, user) in [(0, "ubash"), (1, "ufish"), (2, "uash")] {
        let connection = connect(&dir, port, user);
        let (mirror, root) = allowed(&dir, &connection, user);
        runs(&mirror, &root, &connection, user);
        stops(&mirror, &root, &connection, user);
        forwards(&mirror, &root, &connection, user, 18_080 + n);
        mirror.close();
        connection.close();
        let _ = ide_mirror::remove(&dir.join(format!("copy-{user}")));
    }
    let _ = std::fs::remove_dir_all(&dir);
}
