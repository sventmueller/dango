use super::*;

fn connection() -> Arc<Connection> {
    Connection::new(
        Target {
            host: "box".into(),
            port: Some(2222),
            user: Some("sven".into()),
            folder: "~/app".into(),
        },
        PathBuf::from("/tmp/c"),
        Vec::new(),
    )
}

#[test]
fn every_command_goes_through_the_socket_to_the_destination() {
    let connection = connection();
    let mut local = Command::new("/Users/me/.local/bin/claude");
    local
        .args(["--output-format", "stream-json"])
        .env("SECRET_KEY", "x")
        .env("CLAUDE_CODE_ENTRYPOINT", "tapa");
    let wrapped = connection.wrap(&local, &["CLAUDE_CODE_ENTRYPOINT"]);
    let args: Vec<String> = wrapped.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    assert_eq!(
        &args[..13],
        [
            "-T",
            "-o",
            "BatchMode=yes",
            "-S",
            "/tmp/c",
            "-o",
            "ControlMaster=no",
            "-o",
            "ProxyCommand=/usr/bin/false",
            "-o",
            "LogLevel=ERROR",
            "-p",
            "2222"
        ]
    );
    assert_eq!(args[14], "sven@box");
    let encoded = args[15].split("printf %s ").nth(1).unwrap().split('|').next().unwrap();
    let decode = if cfg!(target_vendor = "apple") { "-D" } else { "-d" };
    let output = Command::new("/bin/sh")
        .args(["-c", &format!("printf %s {encoded}|base64 {decode}")])
        .output()
        .unwrap();
    let script = String::from_utf8_lossy(&output.stdout);
    assert!(script.contains("cd \"$HOME\"/'app'||exit 1;"), "{script}");
    assert!(script.ends_with("exec env 'CLAUDE_CODE_ENTRYPOINT=tapa' 'claude' '--output-format' 'stream-json'"));
    assert!(!script.contains("SECRET_KEY"), "only the variables kept travel (R24)");
}

#[test]
fn the_shell_that_forwards_the_agent_has_a_connection_of_its_own() {
    let shell = connection().agent_shell();
    let args: Vec<String> = shell.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    assert!(args.contains(&"-A".to_string()));
    assert!(args.contains(&"ControlPath=none".to_string()), "{args:?}");
    assert!(!args.contains(&"-S".to_string()), "not through the master");
    assert!(args.contains(&"sven@box".to_string()));
}

#[test]
fn a_terminal_waits_for_the_connection_then_opens_the_shell_there() {
    let connection = connection();
    let (program, args) = connection.terminal_program(
        "exec /bin/sh -c 'x'",
        "Verbinde mit sven@box …",
        Path::new("/Applications/The App"),
        Path::new("/tmp/bin"),
    );
    assert_eq!(program, PathBuf::from("/bin/sh"));
    assert_eq!(args[0], "-c");
    let script = &args[1];
    assert!(
        script.contains("'-S' '/tmp/c' '-O' 'check' '-p' '2222' '--' 'sven@box'"),
        "{script}"
    );
    assert!(
        script.ends_with(
            r#"exec '/Applications/The App' '--remote-terminal' '/tmp/bin/.forward.json' 'exec /bin/sh -c '\''x'\'''"#
        ),
        "{script}"
    );
    assert!(script.contains("'Verbinde mit sven@box …'"));
}

#[test]
fn the_probe_reads_the_home_folder_and_the_programs_installed() {
    let probe = Probe::read(
        "HOME=/home/sven\nclaude\nmotd line\nopencode\n",
        &["claude", "codex", "opencode"],
    );
    assert_eq!(probe.home.as_deref(), Some("/home/sven"));
    assert_eq!(probe.installed, ["claude", "opencode"]);
    assert_eq!(Probe::read("HOME=\n", &["claude"]), Probe::default());
}

/// A connection whose ssh reads a configuration that holds every command in a `Match exec` for a minute, as one
/// that waits for a network may, with its socket in a folder of its own.
fn held(dir: &Path) -> Arc<Connection> {
    let config = dir.join("config");
    std::fs::write(&config, "Match exec \"sleep 60\"\n  User x\n").unwrap();
    let options = vec!["-F".to_string(), config.to_string_lossy().into_owned()];
    Connection::with_options(connection().target.clone(), dir.join("c"), Vec::new(), options, None)
}

#[test]
fn opening_runs_no_ssh_on_the_calling_thread() {
    let dir = ide_core::testing::scratch("remote-open");
    let connection = held(&dir);
    std::fs::write(dir.join("c"), "").unwrap();
    let started = std::time::Instant::now();
    connection.open(|_| {});
    let took = started.elapsed();
    let master = first_master(&connection).expect("the master started");
    connection.close();
    assert!(took < Duration::from_secs(5), "{took:?}");
    assert_eq!(connection.state(), State::Closed);
    assert!(
        Supervisor::global().wait(master, Duration::ZERO).is_some(),
        "close waits for the master's end"
    );
    assert!(!dir.join("c").exists());
}

fn first_master(connection: &Connection) -> Option<ProcessId> {
    let mut machine = connection.machine.lock_ignoring_poison();
    // Openings count from 1, and these tests make few.
    (1..5).find_map(|opening| machine.masters(opening).map(|masters| masters.first))
}

fn gone(master: ProcessId) -> bool {
    Supervisor::global().wait(master, Duration::ZERO).is_some()
}

#[test]
fn opening_while_it_closes_starts_a_new_master_once_the_old_one_is_gone() {
    let dir = ide_core::testing::scratch("remote-reopen");
    let connection = held(&dir);
    connection.open(|_| {});
    let old = first_master(&connection).expect("the master started");
    connection.close_behind();
    assert_eq!(connection.state(), State::Closed, "closed at once");
    let (tell, told) = std::sync::mpsc::channel();
    connection.open(move |state| tell.send(state.clone()).unwrap());
    assert_eq!(connection.state(), State::Connecting, "the opening is not lost");
    // It hears of the opening only once the new master started.
    assert_eq!(told.recv_timeout(Duration::from_secs(10)), Ok(State::Connecting));
    assert!(gone(old), "the old master went first");
    assert!(first_master(&connection).is_some_and(|new| new != old));
    assert!(told.try_recv().is_err(), "nothing but the opening is told");
    connection.close();
    assert_eq!(connection.state(), State::Closed);
}

#[test]
fn closing_after_that_opening_leaves_it_closed_and_waits_for_the_end() {
    let dir = ide_core::testing::scratch("remote-reclose");
    let connection = held(&dir);
    connection.open(|_| {});
    let old = first_master(&connection).expect("the master started");
    connection.close_behind();
    connection.open(|state| panic!("called off, yet {state:?}"));
    connection.close();
    assert_eq!(connection.state(), State::Closed);
    assert!(gone(old), "a second close waits as the first does");
    assert_eq!(first_master(&connection), None);
    connection.open(|_| {});
    assert_eq!(connection.state(), State::Connecting);
    connection.close();
}

#[test]
fn a_question_to_the_master_gives_up_at_its_limit() {
    let dir = ide_core::testing::scratch("remote-check");
    let connection = Connection {
        limit: Duration::from_millis(300),
        ..Arc::into_inner(held(&dir)).unwrap()
    };
    std::os::unix::net::UnixListener::bind(dir.join("c")).unwrap();
    let started = std::time::Instant::now();
    assert!(!connection.check(&connection.control));
    let took = started.elapsed();
    assert!(took < Duration::from_secs(5), "{took:?}");
}

#[test]
fn sockets_of_instances_that_are_gone_are_ended_and_removed() {
    use std::os::unix::net::UnixListener;
    let remote = ide_core::testing::scratch("remote-stale");
    let dir = remote.join("w");
    std::fs::create_dir_all(&dir).unwrap();
    let mut gone = Command::new("/usr/bin/true").spawn().unwrap();
    gone.wait().unwrap();
    let ours = control_path(&dir);
    let unnamed = dir.join(UNNAMED_SOCKET);
    let left = dir.join(format!("{SOCKET_PREFIX}{}-0", gone.id()));
    let other = dir.join("bin");
    for path in [&ours, &unnamed, &other] {
        UnixListener::bind(path).unwrap();
    }
    let above = remote.join(format!("{SOCKET_PREFIX}{}-1", gone.id()));
    let mark = remote.join(format!("{SOCKET_PREFIX}{}-1.more", gone.id()));
    drop(UnixListener::bind(&above).unwrap());
    std::fs::write(&mark, "1").unwrap();
    let master = UnixListener::bind(&left).unwrap();
    let asked = std::thread::spawn(move || master.accept().is_ok());
    end_stale(&remote, false);
    assert!(
        unnamed.exists(),
        "an earlier version's unnamed socket stays while another instance runs, which may own it"
    );
    end_stale(&remote, true);
    assert!(asked.join().unwrap(), "ssh asked the master left behind to exit");
    assert!(!left.exists() && !unnamed.exists() && !above.exists() && !mark.exists());
    assert!(
        ours.exists() && other.exists(),
        "this instance's socket and other files stay"
    );
}

#[test]
fn the_last_line_of_ssh_says_why_it_ended() {
    assert_eq!(
        last_message("Warning: x\nsven@box: Permission denied (publickey,password).\n\n"),
        "sven@box: Permission denied (publickey,password)."
    );
    assert_eq!(last_message(""), "");
}

#[test]
fn a_control_socket_too_deep_for_macos_goes_to_a_short_folder_of_the_user() {
    let scratch = ide_core::testing::scratch("remote-deep");
    let deep = scratch.join("a".repeat(70));
    std::fs::create_dir_all(&deep).unwrap();
    let path = control_path(&deep);
    assert!(path.as_os_str().len() <= MAX_CONTROL_PATH, "{}", path.display());
    let owner = std::os::unix::fs::MetadataExt::uid(&std::fs::metadata(&deep).unwrap());
    assert_eq!(path.parent(), Some(short_dir_of(owner).as_path()));
    let shallow = control_path(Path::new("/tmp"));
    assert_eq!(shallow.parent(), Some(Path::new("/tmp")));
}
