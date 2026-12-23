use std::os::unix::fs::PermissionsExt as _;

use super::*;

/// A host whose `systemctl` and `loginctl` are scripts in `dir` that log their arguments and answer as given.
fn host(dir: &Path, systemctl_works: bool, linger: &str) -> System {
    let log = dir.join("log");
    let script = |name: &str, body: &str| {
        let path = dir.join(name);
        std::fs::write(
            &path,
            format!("#!/bin/sh\necho \"{name} $*\" >> '{}'\n{body}\n", log.display()),
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path.to_string_lossy().into_owned()
    };
    let exit = if systemctl_works { "exit 0" } else { "exit 1" };
    System {
        home: dir.join("home"),
        config: dir.join("home/.config"),
        program: dir.join("bin/ide-server"),
        systemctl: script("systemctl", exit),
        loginctl: script("loginctl", &format!("printf '{linger}\\n'")),
    }
}

fn logged(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("log")).unwrap_or_default()
}

#[test]
fn a_host_with_systemd_gets_an_enabled_unit_and_tells_about_linger() {
    let dir = ide_core::testing::Scratch::new("service-setup");
    let system = host(dir.path(), true, "no");
    let found = setup_in(&system).unwrap();
    assert!(found.systemd);
    if std::env::var_os("USER").is_some() {
        assert_eq!(found.linger, Some(false));
    }
    let text = std::fs::read_to_string(system.unit()).unwrap();
    assert!(
        text.contains(&format!("ExecStart={} serve\n", system.program.display())),
        "{text}"
    );
    assert!(text.contains("Restart=on-failure") && text.contains("WantedBy=default.target"));
    let log = logged(dir.path());
    assert!(
        log.contains("systemctl --user daemon-reload\nsystemctl --user enable ide-server.service"),
        "{log}"
    );
}

#[test]
fn setting_up_again_replaces_the_unit_and_keeps_its_permissions() {
    let dir = ide_core::testing::Scratch::new("service-again");
    let system = host(dir.path(), true, "no");
    setup_in(&system).unwrap();
    let unit = system.unit();
    let first = std::fs::read_to_string(&unit).unwrap();
    std::fs::write(&unit, "[Unit]\n").unwrap();
    std::fs::set_permissions(&unit, std::fs::Permissions::from_mode(0o600)).unwrap();
    setup_in(&system).unwrap();
    assert_eq!(std::fs::read_to_string(&unit).unwrap(), first);
    assert_eq!(unit.metadata().unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_host_without_systemd_keeps_the_detached_start() {
    let dir = ide_core::testing::Scratch::new("service-none");
    let system = host(dir.path(), false, "yes");
    assert_eq!(
        setup_in(&system).unwrap(),
        Setup {
            systemd: false,
            linger: None
        }
    );
    assert!(!system.unit().exists());
    uninstall_in(&system).unwrap();
    assert!(!logged(dir.path()).contains("disable"), "nothing to remove");
}

#[test]
fn uninstalling_stops_the_unit_and_removes_it() {
    let dir = ide_core::testing::Scratch::new("service-uninstall");
    let system = host(dir.path(), true, "yes");
    setup_in(&system).unwrap();
    uninstall_in(&system).unwrap();
    assert!(!system.unit().exists());
    assert!(logged(dir.path()).contains("systemctl --user disable --now ide-server.service"));
}

#[test]
fn the_unit_runs_the_installed_link_while_this_program_is_the_one_it_names() {
    let dir = ide_core::testing::Scratch::new("service-exec");
    let home = dir.path().join("home");
    let versioned = dir.path().join("state/1.0/ide-server");
    std::fs::create_dir_all(versioned.parent().unwrap()).unwrap();
    std::fs::create_dir_all(home.join(".local/bin")).unwrap();
    std::fs::write(&versioned, "").unwrap();
    std::os::unix::fs::symlink(&versioned, home.join(INSTALLED)).unwrap();
    assert_eq!(exec_of(&versioned, &home), "%h/.local/bin/ide-server");
    let elsewhere = dir.path().join("other");
    std::fs::write(&elsewhere, "").unwrap();
    assert_eq!(exec_of(&elsewhere, &home), elsewhere.to_string_lossy());
}

#[test]
fn a_path_with_spaces_is_quoted_for_systemd() {
    assert!(unit_text("/srv/my tools/ide-server").contains("ExecStart=\"/srv/my tools/ide-server\" serve\n"));
    assert!(unit_text("/a\"b").contains("ExecStart=\"/a\\\"b\" serve\n"));
}

#[test]
fn linger_reads_yes_and_no_only() {
    assert_eq!(linger_of("yes\n"), Some(true));
    assert_eq!(linger_of("no"), Some(false));
    assert_eq!(linger_of(""), None);
}
