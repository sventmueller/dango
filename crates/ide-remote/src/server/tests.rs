use std::io::Write as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;

use super::*;

/// Runs `script` in `/bin/sh` with `home` as the home folder and `input` on standard input.
fn sh(script: &str, home: &Path, input: &[u8]) -> (Option<i32>, String) {
    let mut child = std::process::Command::new("/bin/sh")
        .args(["-c", script])
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
    )
}

/// A stand-in for the server's program: answers `version` and `setup`, and logs `stop` and `uninstall` to `log`.
fn program(log: &Path) -> Vec<u8> {
    format!(
        "#!/bin/sh\ncase \"$1\" in version) echo 1.2.3;; setup) echo '{{\"systemd\":true,\"linger\":false}}';; \
         *) echo \"$1\" >> '{}';; esac\n",
        log.display()
    )
    .into_bytes()
}

fn state(home: &Path, version: &str) -> PathBuf {
    home.join(".local/state/local.test").join(version).join("ide-server")
}

#[test]
fn an_upload_lands_in_its_versions_folder_behind_the_link_and_runs_the_setup() {
    let dir = ide_core::testing::Scratch::new("server-install");
    let home = dir.path().join("home");
    let old = state(&home, "1.0");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old, "old").unwrap();
    let (code, printed) = sh(
        &install_script("local.test", "1.1"),
        &home,
        &program(&dir.path().join("log")),
    );
    assert_eq!(code, Some(0));
    let setup: Setup = serde_json::from_str(printed.trim()).unwrap();
    assert!(setup.ends_at_logout());
    let installed = state(&home, "1.1");
    assert_eq!(
        std::fs::read_link(home.join(".local/bin/ide-server")).unwrap(),
        installed
    );
    assert_eq!(
        std::fs::metadata(&installed).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert!(!old.exists(), "another version's program goes");
    let leftovers: Vec<_> = std::fs::read_dir(installed.parent().unwrap()).unwrap().collect();
    assert_eq!(leftovers.len(), 1, "no half-written file stays");
}

#[test]
fn a_program_the_host_cannot_run_is_not_linked() {
    let dir = ide_core::testing::Scratch::new("server-install-broken");
    let home = dir.path().join("home");
    let (code, _) = sh(&install_script("local.test", "1.1"), &home, b"#!/bin/sh\nexit 3\n");
    assert_eq!(code, Some(3));
    assert!(!home.join(".local/bin/ide-server").exists());
    assert!(!state(&home, "1.1").exists());
    assert_eq!(
        std::fs::read_dir(state(&home, "1.1").parent().unwrap())
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn removing_stops_the_server_and_takes_its_program_link_and_data() {
    let dir = ide_core::testing::Scratch::new("server-uninstall");
    let home = dir.path().join("home");
    let log = dir.path().join("log");
    sh(&install_script("local.test", "1.1"), &home, &program(&log));
    let data = home.join(".local/share/local.test");
    std::fs::create_dir_all(&data).unwrap();
    let (code, _) = sh(&uninstall_script("local.test"), &home, &[]);
    assert_eq!(code, Some(0));
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "stop\nuninstall\n");
    assert!(std::fs::symlink_metadata(home.join(".local/bin/ide-server")).is_err());
    assert!(!home.join(".local/state/local.test").exists() && !data.exists());
}

#[test]
fn removing_leaves_a_server_someone_else_linked() {
    let dir = ide_core::testing::Scratch::new("server-uninstall-foreign");
    let home = dir.path().join("home");
    let foreign = dir.path().join("opt/ide-server");
    std::fs::create_dir_all(foreign.parent().unwrap()).unwrap();
    std::fs::write(&foreign, program(&dir.path().join("log"))).unwrap();
    std::fs::set_permissions(&foreign, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::create_dir_all(home.join(".local/bin")).unwrap();
    std::os::unix::fs::symlink(&foreign, home.join(".local/bin/ide-server")).unwrap();
    sh(&uninstall_script("local.test"), &home, &[]);
    assert!(home.join(".local/bin/ide-server").exists());
}

#[test]
fn the_probe_finds_the_system_and_the_server_with_its_version() {
    let dir = ide_core::testing::Scratch::new("server-probe");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let read = |home: &Path| {
        let (_, printed) = sh(Found::PROBE, home, &[]);
        let mut found = Found::default();
        for line in printed.lines() {
            assert!(found.read_line(line), "{line}");
        }
        found
    };
    assert_eq!(read(&home).server, None);
    sh(
        &install_script("local.test", "1.1"),
        &home,
        &program(&dir.path().join("log")),
    );
    assert_eq!(
        read(&home).server,
        Some(Server {
            version: "1.2.3".into(),
            ours: true
        })
    );
}

#[test]
fn only_a_linux_host_the_app_carries_a_server_for_is_offered_one() {
    let mut found = Found::default();
    assert!(found.read_line("SYSTEM=Linux x86_64"));
    assert_eq!(found.arch, Some("x86_64"));
    assert!(found.wants_install() && !found.wants_update("1.1"));
    found.read_line("SYSTEM=Linux arm64");
    assert_eq!(found.arch, Some("aarch64"));
    for other in [
        "SYSTEM=Darwin arm64",
        "SYSTEM=Linux armv7l",
        "SYSTEM=",
        "SYSTEM=FreeBSD amd64",
    ] {
        found.read_line(other);
        assert_eq!(found.arch, None, "{other}");
        assert!(!found.wants_install());
    }
    assert!(!found.read_line("HOME=/home/x"));
}

#[test]
fn only_the_servers_the_app_installed_are_updated() {
    let mut found = Found::default();
    found.read_line("SYSTEM=Linux aarch64");
    found.read_line("SERVER=/home/x/.local/bin/ide-server\t1.0");
    assert!(!found.wants_install());
    assert!(found.wants_update("1.1") && !found.wants_update("1.0"));
    found.read_line("SERVER=/usr/local/bin/ide-server\t1.0");
    assert!(!found.wants_update("1.1"), "someone else's");
    found.read_line("SERVER=/home/x/.local/bin/ide-server");
    assert_eq!(found.server.as_ref().map(|server| server.version.as_str()), Some(""));
    assert!(found.wants_update("1.1"), "too old to say its version");
}

#[test]
fn an_older_app_leaves_a_later_server_in_place() {
    let mut found = Found::default();
    found.read_line("SYSTEM=Linux x86_64");
    found.read_line("SERVER=/home/x/.local/bin/ide-server\t1.0.35");
    assert!(!found.wants_update("1.0.34"), "another Mac installed a later one");
    assert!(found.wants_update("1.0.100"), "numbers, not text, decide");
    assert!(!found.wants_update("1.0.35"));
}

#[test]
fn the_running_server_tells_its_version_and_its_work() {
    let status = r#"{"instance": "1-2", "version": "1.0.35", "pid": 1, "running": ["claude"]}"#;
    let running = running_of(status).expect("a status");
    assert_eq!(running.version, "1.0.35");
    assert!(!running.idle());
    let silent = running_of(r#"{"version": "1.0.49"}"#);
    assert_eq!(
        silent, None,
        "one that does not say what runs in it is not taken for idle"
    );
    assert!(running_of(r#"{"version": "1.0.35", "running": []}"#).is_some_and(|running| running.idle()));
    let unsure = running_of(r#"{"version": "1.0.49", "running": [], "unknown": true}"#).expect("a status");
    assert!(!unsure.idle(), "a server that cannot tell is not idle (E454)");
    let now = running_of(r#"{"version": "1.0.50", "work": ["claude"], "unsure": true}"#).expect("a status");
    assert!(now.unknown && now.running == ["claude"]);
    assert_eq!(running_of(""), None, "no server answers");
}

#[test]
fn a_restart_in_one_step_says_what_keeps_the_server() {
    assert_eq!(idle_restart_of("\"restarted\"\n"), Ok(IdleRestart::Restarted));
    let busy = idle_restart_of(r#"{"busy":{"instance":"1-2","version":"1.0.49","running":[],"unknown":true}}"#);
    let Ok(IdleRestart::Busy(running)) = busy else {
        panic!("not busy: {busy:?}");
    };
    assert!(running.unknown && !running.idle());
    assert!(matches!(idle_restart_of("not json"), Err(Failed::Other(_))));
}

#[test]
fn the_server_ends_at_logout_only_under_systemd_without_linger() {
    let setup = |systemd, linger| Setup { systemd, linger };
    assert!(setup(true, Some(false)).ends_at_logout());
    assert!(!setup(true, Some(true)).ends_at_logout());
    assert!(!setup(true, None).ends_at_logout());
    assert!(!setup(false, None).ends_at_logout());
}

/// A connection whose ssh reads no configuration and has no master to go through, so it fails at once.
fn unreachable(dir: &Path) -> Arc<Connection> {
    let target = crate::Target {
        host: "box".into(),
        port: None,
        user: None,
        folder: String::new(),
    };
    let options = vec!["-F".to_owned(), "/dev/null".to_owned()];
    Connection::with_options(target, dir.join("c"), Vec::new(), options, None)
}

#[test]
fn a_host_ssh_cannot_reach_takes_nothing() {
    let dir = ide_core::testing::Scratch::new("server-unreachable");
    let connection = unreachable(dir.path());
    let program = dir.path().join("ide-server");
    std::fs::write(&program, "x").unwrap();
    assert!(matches!(
        install(&connection, &program, "local.test", "1.1"),
        Err(Failed::Other(_))
    ));
    assert!(matches!(
        install(&connection, &dir.path().join("missing"), "local.test", "1.1"),
        Err(Failed::Other(_))
    ));
    assert!(uninstall(&connection, "local.test").is_err());
}

#[test]
fn an_upload_the_host_broke_off_says_why_the_script_ended() {
    let finished = |code, said: &str| Finished {
        ending: Ending::Code(code),
        stdout: b"out".to_vec(),
        stderr: ide_process::complete::Diagnostics {
            text: said.to_owned(),
            truncated: false,
        },
    };
    let cut = || Some(io::ErrorKind::BrokenPipe.into());
    assert_eq!(printed(finished(0, ""), None), Ok("out".to_owned()));
    assert!(matches!(printed(finished(0, ""), cut()), Err(Failed::Other(_))));
    assert_eq!(printed(finished(CANNOT_RUN, ""), cut()), Err(Failed::CannotRun));
    assert_eq!(
        printed(finished(1, "No space left\n"), cut()),
        Err(Failed::Other("No space left".to_owned()))
    );
}
