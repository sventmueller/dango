use std::os::unix::net::UnixListener;
use std::process::Stdio;

use super::*;

#[test]
fn the_own_agents_profile_writes_only_in_its_folders_except_git_and_reads_no_credentials() {
    let profile = Profile::own(
        &[PathBuf::from("/w/my \"shop\""), PathBuf::from("/nonexistent-w/x")],
        Path::new("/nonexistent-home"),
    )
    .render();
    let server = server_rules(&resolved(&ide_core::paths::data_dir()));
    let secrets: Vec<String> = CREDENTIAL_FILES
        .iter()
        .chain(KEY_FOLDERS)
        .map(|file| format!("(subpath \"/nonexistent-home/{file}\")"))
        .collect();
    assert_eq!(
        profile.strip_suffix(server.as_str()).unwrap_or(&profile),
        format!(
            "(version 1)\n(allow default)\n(deny network*)\n(allow network* (remote unix-socket))\n\
             (deny file-read* {})\n\
             (deny file-write*)\n(allow file-write* (subpath \"/w/my \\\"shop\\\"\") (subpath \"/nonexistent-w/x\") \
             (literal \"/dev/null\") (regex #\"^/dev/tty\") (regex #\"^/dev/fd/\"))\n\
             (deny file-write* (subpath \"/nonexistent-w/x/.git\") (subpath \"/w/my \\\"shop\\\"/.git\") {})\n",
            secrets.join(" "),
            secrets.join(" ")
        )
    );
}

#[test]
fn a_git_file_leads_to_its_git_folder_and_that_one_to_the_shared_one() {
    let scratch = ide_core::testing::scratch("sandbox-git-folders");
    let (work, store) = (scratch.join("work"), scratch.join("store"));
    std::fs::create_dir_all(store.join("gitdirs/work")).unwrap();
    std::fs::create_dir_all(store.join("common")).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join(".git"), "gitdir: ../store/gitdirs/work\n").unwrap();
    std::fs::write(store.join("gitdirs/work/commondir"), "../../common\n").unwrap();
    let (work, store) = (resolved(&work), resolved(&store));
    let mut expected = vec![work.join(".git"), store.join("gitdirs/work"), store.join("common")];
    expected.sort();
    assert_eq!(git_folders(std::slice::from_ref(&work)), expected);
    assert_eq!(git_folders(std::slice::from_ref(&store)), [store.join(".git")]);
}

/// The scratch folder of a test that runs the own agent's profile: a project with a git folder, a linked worktree
/// whose git folder lies in another writable folder, and a home folder with credentials.
struct OwnScratch {
    scratch: ide_core::testing::Scratch,
    project: PathBuf,
    worktree: PathBuf,
    store: PathBuf,
    home: PathBuf,
}

fn own_scratch() -> OwnScratch {
    let scratch = ide_core::testing::scratch("sandbox-own");
    let (project, worktree) = (scratch.join("project"), scratch.join("worktree"));
    let (store, home) = (scratch.join("store"), scratch.join("home"));
    for folder in [
        project.join(".git/hooks"),
        worktree.clone(),
        store.join("gitdirs/worktree"),
        store.join("common"),
        home.join(".ssh"),
        home.join(".cargo"),
    ] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(worktree.join(".git"), "gitdir: ../store/gitdirs/worktree\n").unwrap();
    std::fs::write(store.join("gitdirs/worktree/commondir"), "../../common\n").unwrap();
    std::fs::write(home.join(".ssh/id_ed25519"), "secret").unwrap();
    std::fs::write(home.join(".netrc"), "machine x password y").unwrap();
    std::fs::write(home.join(".cargo/credentials.toml"), "token = \"x\"").unwrap();
    std::fs::write(home.join(".cargo/config.toml"), "").unwrap();
    OwnScratch {
        scratch,
        project,
        worktree,
        store,
        home,
    }
}

#[test]
fn the_own_agent_writes_no_git_folder_and_reads_no_credential_under_sandbox_exec() {
    let own = own_scratch();
    let profile = Profile::own(
        &[own.project.clone(), own.worktree.clone(), own.store.clone()],
        &own.home,
    );
    let path = |p: &Path| p.display().to_string();
    let write = |p: &Path| format!("echo x > '{}'", path(p));
    let read = |p: &Path| format!("cat '{}'", path(p));
    assert!(sandboxed(&profile, &write(&own.project.join("made"))));
    assert!(sandboxed(&profile, &write(&own.store.join("other"))));
    assert!(sandboxed(&profile, &read(&own.home.join(".cargo/config.toml"))));
    for refused in [
        write(&own.project.join(".git/hooks/x")),
        write(&own.project.join(".git/config")),
        format!("rm -rf '{}'", path(&own.project.join(".git"))),
        write(&own.worktree.join(".git")),
        write(&own.store.join("gitdirs/worktree/HEAD")),
        write(&own.store.join("common/config")),
        read(&own.home.join(".ssh/id_ed25519")),
        read(&own.home.join(".netrc")),
        read(&own.home.join(".cargo/credentials.toml")),
    ] {
        assert!(!sandboxed(&profile, &refused), "{refused}");
    }
    assert!(own.project.join(".git/hooks").is_dir());
    assert!(!own.project.join(".git/hooks/x").exists());
    assert!(!own.store.join("common/config").exists());
    drop(own.scratch);
}

#[test]
fn nested_repositories_linked_secrets_and_secrets_in_a_writable_home_stay_shut_under_sandbox_exec() {
    let own = own_scratch();
    let nested = own.project.join("vendor/lib");
    let dotfiles = own.scratch.join("dotfiles");
    for folder in [nested.join(".git/hooks"), dotfiles.clone()] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(dotfiles.join("npmrc"), "//registry/:_authToken=x").unwrap();
    std::os::unix::fs::symlink(dotfiles.join("npmrc"), own.home.join(".npmrc")).unwrap();
    let profile = Profile::own(&[own.project.clone(), dotfiles.clone()], &own.home);
    let path = |p: &Path| p.display().to_string();
    assert!(sandboxed(
        &profile,
        &format!("echo x > '{}'", path(&nested.join("made")))
    ));
    for refused in [
        format!("echo x > '{}'", path(&nested.join(".git/hooks/pre-commit"))),
        format!("cat '{}'", path(&dotfiles.join("npmrc"))),
        format!("echo x > '{}'", path(&dotfiles.join("npmrc"))),
    ] {
        assert!(!sandboxed(&profile, &refused), "{refused}");
    }
    let home = Profile::own(std::slice::from_ref(&own.home), &own.home);
    assert!(sandboxed(
        &home,
        &format!("echo x > '{}'", path(&own.home.join("notes")))
    ));
    for refused in [
        format!("echo x >> '{}'", path(&own.home.join(".netrc"))),
        format!("echo x > '{}'", path(&own.home.join(".ssh/authorized_keys"))),
    ] {
        assert!(!sandboxed(&home, &refused), "{refused}");
    }
    assert!(!own.home.join(".ssh/authorized_keys").exists());
    drop(own.scratch);
}

#[test]
fn nested_repositories_are_found_but_not_in_build_output_or_through_links() {
    let scratch = ide_core::testing::scratch("sandbox-nested-git");
    let project = scratch.join("project");
    for folder in [
        project.join(".git"),
        project.join("vendor/clone/.git"),
        project.join("modules/sub"),
        project.join("target/debug/repo/.git"),
        project.join("node_modules/pkg/.git"),
        scratch.join("store/modules/sub"),
        scratch.join("outside/.git"),
    ] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(
        project.join("target/CACHEDIR.TAG"),
        "Signature: 8a477f597d28d172789f06886806bc55",
    )
    .unwrap();
    std::fs::write(project.join("modules/sub/.git"), "gitdir: ../../../store/modules/sub\n").unwrap();
    std::os::unix::fs::symlink(scratch.join("outside"), project.join("linked")).unwrap();
    let (project, store) = (resolved(&project), resolved(&scratch.join("store")));
    let mut expected = vec![
        project.join(".git"),
        project.join("modules/sub/.git"),
        project.join("vendor/clone/.git"),
        store.join("modules/sub"),
    ];
    expected.sort();
    assert_eq!(all_git_folders(std::slice::from_ref(&project)), expected);
    assert_eq!(git_folders(std::slice::from_ref(&project)), [project.join(".git")]);
}

#[test]
fn a_linked_secret_is_kept_where_the_link_leads_too() {
    let scratch = ide_core::testing::scratch("sandbox-linked-secret");
    let (home, dotfiles) = (scratch.join("home"), scratch.join("dotfiles"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(dotfiles.join("gnupg")).unwrap();
    std::os::unix::fs::symlink(dotfiles.join("gnupg"), home.join(".gnupg")).unwrap();
    let secrets = secret_paths(&home);
    let (home, dotfiles) = (resolved(&home), resolved(&dotfiles));
    assert!(secrets.contains(&home.join(".gnupg")), "{secrets:?}");
    assert!(secrets.contains(&dotfiles.join("gnupg")), "{secrets:?}");
    assert_eq!(
        secrets.len(),
        CREDENTIAL_FILES.len() + KEY_FOLDERS.len() + 1,
        "{secrets:?}"
    );
}

#[test]
fn a_gate_hides_the_home_folder_but_its_tools_and_its_own_folders() {
    let profile = Profile::gate(
        &[PathBuf::from("/Users/a/Repos/shop-order")],
        Path::new("/nonexistent-temp/run-1"),
        Path::new("/Users/a"),
    )
    .readable(&[PathBuf::from("/Users/a/Repos/splat")])
    .unreadable(&[PathBuf::from("/Users/a/Repos/shop/.git/config")])
    .render();
    for hidden in ["/Users/a", "/Users", "/Volumes"] {
        assert!(
            profile.contains(&format!("(deny file-read* (subpath \"{hidden}\"))")),
            "{profile}"
        );
    }
    assert!(profile.contains("(subpath \"/Users/a/.cargo\")"), "{profile}");
    assert!(
        profile.contains("(subpath \"/Users/a/.config/git/ignore\")"),
        "{profile}"
    );
    assert!(profile.contains("(subpath \"/Users/a/Repos/splat\")"), "{profile}");
    assert!(
        profile.contains(
            "(allow file-read-metadata (literal \"/Users\") (literal \"/Users/a\") (literal \"/Users/a/.config\") \
             (literal \"/Users/a/.config/git\") (literal \"/Users/a/.local\")"
        ),
        "{profile}"
    );
    assert!(profile.contains("(literal \"/Users/a/Repos\")"), "{profile}");
    assert!(
        profile.contains(
            "(deny file-read* (subpath \"/Users/a/.cargo/credentials\") (subpath \"/Users/a/.cargo/credentials.toml\")"
        ),
        "{profile}"
    );
    assert!(
        profile.contains("(subpath \"/Users/a/Repos/shop/.git/config\"))\n"),
        "{profile}"
    );
    assert!(profile.contains("(deny network*)\n"), "{profile}");
    assert!(
        !profile.contains("(allow network* (remote unix-socket))"),
        "no socket is open: {profile}"
    );
    assert!(profile.contains("(subpath \"/nonexistent-temp/run-1\")"), "{profile}");
    assert!(
        profile.contains(
            "(deny file-write* (subpath \"/Users/a/Repos/shop-order/.git\") (subpath \"/Users/a/.cargo/credentials\")"
        ),
        "{profile}"
    );
}

#[test]
fn a_gate_reaches_no_service_that_works_for_it_outside_the_sandbox() {
    let gate = Profile::gate(&[PathBuf::from("/w")], Path::new("/t"), Path::new("/h"));
    let off = gate.render();
    for rule in [
        "(deny appleevent-send)\n",
        "(deny lsopen)\n",
        "(deny mach-lookup)\n",
        "(global-name \"com.apple.system.opendirectoryd.libinfo\")",
        "(literal \"/usr/bin/open\")",
        "(literal \"/usr/bin/security\")",
        "(literal \"/bin/launchctl\")",
        "(literal \"/usr/bin/osascript\")",
    ] {
        assert!(off.contains(rule), "{rule}: {off}");
    }
    for closed in [
        "com.apple.SecurityServer",
        "launchservicesd",
        "pasteboard",
        "com.apple.dnssd.service",
    ] {
        assert!(!off.contains(closed), "{closed}: {off}");
    }
    assert!(!off.contains("mDNSResponder"), "{off}");
    let on = gate.network(Network::On).render();
    assert!(on.contains("(global-name \"com.apple.dnssd.service\")"), "{on}");
    assert!(on.contains("(path-literal \"/private/var/run/mDNSResponder\")"), "{on}");
    assert!(!on.contains("com.apple.SecurityServer"), "{on}");
}

#[test]
fn the_own_agents_profile_keeps_out_of_the_server() {
    let profile = Profile::writes_only(&[PathBuf::from("/w")]).render();
    let data = resolved(&ide_core::paths::data_dir());
    assert!(profile.contains(&format!(
        "(deny file-read* file-write* (subpath \"{}\")",
        data.join("server").display()
    )));
    for folder in ["mcp", "server-network"] {
        assert!(
            profile.contains(&format!("(subpath \"{}\")", data.join(folder).display())),
            "{folder}"
        );
    }
    assert!(profile.contains(&format!("^{}/(server|mcp)/", regex(&data))));
    assert!(profile.contains(SERVER_FALLBACK_PREFIX));
    let deny = profile
        .find("(deny network* (remote unix-socket (path-regex")
        .unwrap_or(0);
    let allow = profile
        .find("(allow network* (remote unix-socket))")
        .unwrap_or(usize::MAX);
    assert!(
        allow < deny,
        "the server's socket stays shut after all sockets were allowed"
    );
    assert!(
        !Profile::gate(&[PathBuf::from("/w")], Path::new("/t"), Path::new("/h"))
            .render()
            .contains(SERVER_FALLBACK_PREFIX)
    );
}

#[test]
fn with_the_network_on_unix_sockets_stay_closed_except_the_listed_and_the_temporary_folders() {
    let profile = Profile::gate(&[PathBuf::from("/w")], Path::new("/t"), Path::new("/h"))
        .network(Network::On)
        .sockets(&[PathBuf::from("/var/run/x.sock")])
        .render();
    assert!(
        profile.contains("(deny network* (remote unix-socket) (local unix-socket))"),
        "{profile}"
    );
    assert!(
        profile.contains("(path-literal \"/private/var/run/x.sock\")"),
        "{profile}"
    );
    assert!(profile.contains("(path-regex #\"^/t/\")"), "{profile}");
    assert!(!profile.contains("(path-regex #\"^/w/\")"), "{profile}");
    assert!(!profile.contains("(deny network*)\n"), "{profile}");
}

#[test]
fn paths_in_a_regex_match_only_themselves() {
    assert_eq!(regex(Path::new("/a.b/c+d")), "/a\\.b/c\\+d");
}

/// Runs `script` with `/bin/sh` under `profile`; whether it exited with 0.
fn sandboxed(profile: &Profile, script: &str) -> bool {
    profile
        .command(Path::new("/bin/sh"))
        .unwrap()
        .args(["-c", script])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
}

/// Whether every one of `paths` fits a Unix socket's address, which macOS caps at 103 bytes; a gate's own
/// temporary folder, where the tests then run, lies deeper than that.
fn fit_sockets(paths: &[&Path]) -> bool {
    let fit = paths.iter().all(|path| path.as_os_str().len() < 104);
    if !fit {
        eprintln!("the socket checks are skipped: {paths:?} is too long for a socket's address");
    }
    fit
}

/// A shell command that connects to the Unix socket at `socket`.
fn connect(socket: &Path) -> String {
    format!(
        "/usr/bin/perl -MIO::Socket::UNIX -e 'IO::Socket::UNIX->new(Peer => $ARGV[0]) or exit 3' '{}'",
        socket.display()
    )
}

#[test]
fn a_gate_reads_neither_secrets_in_the_home_folder_nor_a_socket_outside_its_list() {
    let scratch = ide_core::testing::scratch("sandbox-gate");
    let home = scratch.join("home");
    for folder in ["home/.ssh", "home/.cargo", "home/Repos/shop", "temp", "outside"] {
        std::fs::create_dir_all(scratch.join(folder)).unwrap();
    }
    std::fs::write(home.join(".ssh/id_ed25519"), "secret").unwrap();
    std::fs::write(home.join("Repos/.env"), "TOKEN=x").unwrap();
    std::fs::write(home.join(".cargo/config.toml"), "").unwrap();
    std::fs::write(home.join(".cargo/credentials.toml"), "token = \"x\"").unwrap();
    let worktree = home.join("Repos/shop");
    std::fs::write(worktree.join(".git"), "gitdir: /elsewhere\n").unwrap();
    let profile = Profile::gate(std::slice::from_ref(&worktree), &scratch.join("temp"), &home);
    let path = |p: &Path| p.display().to_string();
    let read = |p: &Path| format!("cat '{}'", path(p));
    assert!(!sandboxed(&profile, &read(&home.join(".ssh/id_ed25519"))));
    assert!(!sandboxed(&profile, &read(&home.join("Repos/.env"))));
    assert!(sandboxed(&profile, &read(&home.join(".cargo/config.toml"))));
    assert!(!sandboxed(&profile, &read(&home.join(".cargo/credentials.toml"))));
    assert!(!sandboxed(&profile, "ls /Users/Shared"));
    assert!(sandboxed(
        &profile,
        &format!("cd '{}' && echo x > made", path(&worktree))
    ));
    for change in ["echo 'gitdir: .x' > .git", "rm -f .git", "mv .git moved"] {
        assert!(
            !sandboxed(&profile, &format!("cd '{}' && {change}", path(&worktree))),
            "{change}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(worktree.join(".git")).unwrap(),
        "gitdir: /elsewhere\n"
    );
    assert!(sandboxed(
        &profile,
        &format!("echo x > '{}/made'", path(&scratch.join("temp")))
    ));
    assert!(!sandboxed(
        &profile,
        &format!("echo x > '{}/made'", path(&scratch.join("outside")))
    ));

    let socket = scratch.join("outside/agent.sock");
    if !fit_sockets(&[&socket]) {
        return;
    }
    let _listener = UnixListener::bind(&socket).unwrap();
    assert!(
        !sandboxed(&profile, &connect(&socket)),
        "a socket outside the list stays closed"
    );
    assert!(sandboxed(
        &profile.clone().sockets(std::slice::from_ref(&socket)),
        &connect(&socket)
    ));
}

#[test]
fn a_gate_reaches_sockets_of_its_own_temporary_folder_but_not_those_in_its_worktree() {
    let scratch = ide_core::testing::scratch("sandbox-sockets");
    let (work, temp, home) = (scratch.join("w"), scratch.join("t"), scratch.join("h"));
    for folder in [&work, &temp, &home] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let profile = Profile::gate(std::slice::from_ref(&work), &temp, &home);
    let server = work.join("s.sock");
    if !fit_sockets(&[&server, &temp.join("o.sock")]) {
        return;
    }
    let _listener = UnixListener::bind(&server).unwrap();
    assert!(
        !sandboxed(&profile, &connect(&server)),
        "a server's socket in the worktree stays closed"
    );
    let own = format!(
        "/usr/bin/perl -MIO::Socket::UNIX -e '$l = IO::Socket::UNIX->new(Local => $ARGV[0], Listen => 1) or exit 3; \
         IO::Socket::UNIX->new(Peer => $ARGV[0]) or exit 4' '{}'",
        temp.join("o.sock").display()
    );
    assert!(
        sandboxed(&profile, &own),
        "a socket the gate made in its temporary folder"
    );
}

#[test]
fn a_relaxed_gate_opens_a_terminal_and_a_local_port_and_a_strict_one_neither() {
    let scratch = ide_core::testing::scratch("gate-relaxed");
    let (work, temp, home) = (scratch.join("work"), scratch.join("temp"), scratch.join("home"));
    for folder in [&work, &temp, &home] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let strict = Profile::gate(std::slice::from_ref(&work), &temp, &home);
    let relaxed = strict.clone().loopback().terminals();
    let terminal = "/usr/bin/script -q /dev/null /usr/bin/true < /dev/null";
    let port = "/usr/bin/perl -MIO::Socket::INET -e '$l = IO::Socket::INET->new(Listen => 1, \
                LocalAddr => \"127.0.0.1\", LocalPort => 0) or exit 3; \
                IO::Socket::INET->new(PeerAddr => \"127.0.0.1\", PeerPort => $l->sockport) or exit 4'";
    assert!(!sandboxed(&strict, terminal) && !sandboxed(&strict, port));
    assert!(sandboxed(&relaxed, terminal) && sandboxed(&relaxed, port));
}

#[test]
fn a_strict_gate_reaches_only_the_local_ports_it_was_given() {
    let scratch = ide_core::testing::scratch("gate-ports");
    let (work, temp, home) = (scratch.join("work"), scratch.join("temp"), scratch.join("home"));
    for folder in [&work, &temp, &home] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let listen = || std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let (given, other) = (listen(), listen());
    let port = |listener: &std::net::TcpListener| listener.local_addr().unwrap().port();
    let profile = Profile::gate(std::slice::from_ref(&work), &temp, &home).ports(&[port(&given)]);
    let connect = |port: u16| {
        format!(
            "/usr/bin/perl -MIO::Socket::INET -e 'IO::Socket::INET->new(PeerAddr => \"127.0.0.1\", PeerPort => {port}) \
             or exit 4'"
        )
    };
    assert!(sandboxed(&profile, &connect(port(&given))));
    assert!(!sandboxed(&profile, &connect(port(&other))));
}

#[test]
fn a_gate_starts_no_program_that_hands_work_outside() {
    let scratch = ide_core::testing::scratch("sandbox-programs");
    let (work, temp, home) = (scratch.join("w"), scratch.join("t"), scratch.join("h"));
    for folder in [&work, &temp, &home] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let profile = Profile::gate(std::slice::from_ref(&work), &temp, &home);
    assert!(sandboxed(&profile, "/usr/bin/true"));
    for refused in [
        "/usr/bin/open https://example.com",
        "/usr/bin/security find-generic-password -s x",
        "/bin/launchctl list",
        "/usr/bin/osascript -e 'return 1'",
    ] {
        assert!(!sandboxed(&profile, refused), "{refused}");
    }
}
