use std::os::unix::fs::PermissionsExt;

use super::*;

fn strings(profile: &Profile) -> Vec<String> {
    profile
        .bwrap_args()
        .unwrap()
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

fn at(args: &[String], run: &[&str]) -> Option<usize> {
    args.windows(run.len()).position(|window| window == run)
}

fn text(path: &Path) -> &str {
    path.to_str().unwrap_or_default()
}

/// A gate's profile for the worktree `work` with `home` as the one hidden folder, as under Linux, where the other
/// hidden folders would hide the test's own temporary folder.
fn gate(work: &Path, temp: &Path, home: &Path) -> Profile {
    let mut profile = Profile::gate(&[work.to_path_buf()], temp, home);
    if let Some(confined) = profile.confined.as_mut() {
        confined.hidden = vec![home.to_path_buf()];
        confined.readable.retain(|path| path.starts_with(home));
        confined.unreadable.retain(|path| path.starts_with(home));
        confined.links.clear();
    }
    profile
}

#[test]
fn the_own_agents_profile_writes_only_in_its_folders_and_keeps_the_network_off() {
    let mut profile = Profile::own(
        &[PathBuf::from("/w/shop"), PathBuf::from("/w/more")],
        Path::new("/nonexistent-home"),
    );
    profile.server = None;
    let args = strings(&profile);
    assert_eq!(
        args[..10],
        [
            "--die-with-parent",
            "--new-session",
            "--unshare-pid",
            "--unshare-ipc",
            "--unshare-net",
            "--ro-bind",
            "/",
            "/",
            "--dev",
            "/dev"
        ]
    );
    assert!(at(&args, &["--proc", "/proc"]).is_some(), "{args:?}");
    assert!(at(&args, &["--bind-try", "/w/shop", "/w/shop"]).is_some(), "{args:?}");
    assert!(at(&args, &["--bind-try", "/w/more", "/w/more"]).is_some(), "{args:?}");
    assert!(
        !args.iter().any(|arg| arg == "--tmpfs" || arg == "--symlink"),
        "{args:?}"
    );
    let on = strings(&profile.network(Network::On));
    assert!(!on.iter().any(|arg| arg == "--unshare-net"), "{on:?}");
}

#[test]
fn the_own_agents_profile_binds_its_git_folders_back_read_only_and_covers_credentials() {
    let scratch = ide_core::testing::scratch("bwrap-own");
    let (project, worktree, store) = (scratch.join("project"), scratch.join("worktree"), scratch.join("store"));
    let home = scratch.join("home");
    for folder in [
        project.join(".git/hooks"),
        worktree.clone(),
        store.join("gitdirs/worktree"),
        home.join(".ssh"),
        scratch.join("elsewhere/gitdir"),
    ] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(worktree.join(".git"), "gitdir: ../store/gitdirs/worktree\n").unwrap();
    std::fs::write(home.join(".netrc"), "machine x password y").unwrap();
    let outside = scratch.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join(".git"), "gitdir: ../elsewhere/gitdir\n").unwrap();
    let mut profile = Profile::own(&[project.clone(), worktree.clone(), store.clone(), outside], &home);
    profile.server = None;
    let args = strings(&profile);
    let bound = at(&args, &["--bind-try", text(&project), text(&project)]).unwrap_or(usize::MAX);
    let resolved = |path: &Path| super::super::resolved(path);
    for pointer in [
        resolved(&project.join(".git")),
        resolved(&worktree.join(".git")),
        resolved(&store.join("gitdirs/worktree")),
    ] {
        assert!(
            at(&args, &["--ro-bind-try", text(&pointer), text(&pointer)]).is_some_and(|at| at > bound),
            "{pointer:?} stays unwritable: {args:?}"
        );
    }
    assert!(
        !args.iter().any(|arg| arg.contains("elsewhere")),
        "a git folder outside the writable folders is left alone: {args:?}"
    );
    let (ssh, netrc) = (resolved(&home.join(".ssh")), resolved(&home.join(".netrc")));
    assert!(
        at(&args, &["--tmpfs", text(&ssh), "--remount-ro", text(&ssh)]).is_some(),
        "{args:?}"
    );
    assert!(
        at(&args, &["--ro-bind", "/dev/null", text(&netrc)]).is_some(),
        "{args:?}"
    );
    assert!(
        !args.iter().any(|arg| arg.contains("credentials")),
        "what does not exist is not named: {args:?}"
    );
}

#[test]
fn a_gate_hides_the_home_folder_but_its_tools_its_own_folders_and_no_credentials() {
    let scratch = ide_core::testing::scratch("bwrap-gate");
    let home = scratch.join("home");
    for folder in [
        "home/.cargo/bin",
        "home/.ssh",
        "home/Repos/shop",
        "home/Repos/splat",
        "temp",
    ] {
        std::fs::create_dir_all(scratch.join(folder)).unwrap();
    }
    std::fs::write(home.join(".cargo/credentials.toml"), "token = \"x\"").unwrap();
    std::fs::write(home.join(".ssh/id_ed25519"), "secret").unwrap();
    let work = home.join("Repos/shop");
    std::fs::write(work.join(".git"), "gitdir: /elsewhere\n").unwrap();
    let temp = scratch.join("temp");
    let splat = home.join("Repos/splat");
    let profile = gate(&work, &temp, &home).readable(std::slice::from_ref(&splat));
    let args = strings(&profile);
    let tmpfs = at(&args, &["--tmpfs", text(&home)]).unwrap_or(usize::MAX);
    let cargo = home.join(".cargo");
    let tools = at(&args, &["--tmpfs", text(&cargo)]);
    let worktree = at(&args, &["--bind-try", text(&work), text(&work)]);
    let dependency = at(&args, &["--ro-bind-try", text(&splat), text(&splat)]);
    for bind in [tools, worktree, dependency] {
        assert!(bind.is_some_and(|bind| bind > tmpfs), "{args:?}");
    }
    assert!(
        at(&args, &["--bind-try", text(&temp), text(&temp)]).is_some(),
        "{args:?}"
    );
    let pointer = work.join(".git");
    assert!(
        at(&args, &["--ro-bind-try", text(&pointer), text(&pointer)]).is_some_and(|at| worktree < Some(at)),
        "the worktree's .git stays unwritable: {args:?}"
    );
    let bin = cargo.join("bin");
    assert!(
        at(&args, &["--ro-bind-try", text(&bin), text(&bin)]).is_some_and(|at| tools < Some(at)),
        "the tool folder, still without `credentials`, is sealed with what it holds: {args:?}"
    );
    assert!(
        !args.iter().any(|arg| arg.contains("credentials.toml")),
        "the existing credential file is left out of the sealed folder: {args:?}"
    );
    assert!(
        !args
            .iter()
            .any(|arg| arg.contains(".ssh") || arg.ends_with("credentials")),
        "what is hidden and what does not exist is not named: {args:?}"
    );
    assert!(args.iter().any(|arg| arg == "--unshare-net"), "{args:?}");
}

#[test]
fn hidden_folders_that_do_not_exist_or_lie_inside_another_are_left_out() {
    let scratch = ide_core::testing::scratch("bwrap-hidden");
    let home = scratch.join("home");
    std::fs::create_dir_all(home.join("inner")).unwrap();
    let mut profile = gate(&scratch.join("work"), &scratch.join("temp"), &home);
    if let Some(confined) = profile.confined.as_mut() {
        confined.hidden = vec![home.join("inner"), scratch.join("missing"), home.clone()];
    }
    let args = strings(&profile);
    let covered: Vec<&String> = args
        .windows(2)
        .filter(|pair| pair[0] == "--tmpfs")
        .map(|pair| &pair[1])
        .collect();
    assert_eq!(covered, [text(&home)], "{args:?}");
}

#[test]
fn a_link_below_a_hidden_folder_is_made_again_and_an_unreadable_folder_covered() {
    let scratch = ide_core::testing::scratch("bwrap-links");
    let home = scratch.join("home");
    let config = home.join("Repos/shop/.git/config");
    std::fs::create_dir_all(home.join("Repos/shop/.git")).unwrap();
    std::fs::create_dir_all(&config).unwrap();
    std::fs::create_dir_all(scratch.join("deps")).unwrap();
    let link = home.join("Repos/deps");
    std::os::unix::fs::symlink(scratch.join("deps"), &link).unwrap();
    let common = home.join("Repos/shop/.git");
    let profile = gate(&home.join("Repos/shop-order"), &scratch.join("temp"), &home)
        .readable(std::slice::from_ref(&common))
        .links(std::slice::from_ref(&link))
        .unreadable(std::slice::from_ref(&config));
    let args = strings(&profile);
    assert!(
        at(&args, &["--symlink", text(&scratch.join("deps")), text(&link)]).is_some(),
        "{args:?}"
    );
    let bound = at(&args, &["--ro-bind-try", text(&common), text(&common)]).unwrap_or(usize::MAX);
    let covered = at(&args, &["--tmpfs", text(&config), "--remount-ro", text(&config)]);
    assert!(covered.is_some_and(|covered| covered > bound), "{args:?}");
}

#[test]
fn a_listed_socket_below_a_hidden_folder_is_bound_back_in() {
    let scratch = ide_core::testing::scratch("bwrap-socket");
    let home = scratch.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let socket = home.join("agent.sock");
    let profile = gate(&scratch.join("work"), &scratch.join("temp"), &home)
        .network(Network::On)
        .sockets(std::slice::from_ref(&socket));
    let args = strings(&profile);
    assert!(
        at(&args, &["--bind-try", text(&socket), text(&socket)]).is_some(),
        "{args:?}"
    );
    assert!(!args.iter().any(|arg| arg == "--unshare-net"), "{args:?}");
}

#[test]
fn bwrap_is_found_in_the_path_before_the_usual_place_and_only_when_it_runs() {
    let scratch = ide_core::testing::scratch("bwrap-find");
    let (plain, runs) = (scratch.join("plain"), scratch.join("runs"));
    for folder in [&plain, &runs] {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("bwrap"), "").unwrap();
    }
    let program = runs.join("bwrap");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::join_paths([PathBuf::from("relative"), plain, runs]).unwrap();
    assert_eq!(find_bwrap(Some(&path)), Some(program));
    let usual = Path::new(BWRAP).exists().then(|| PathBuf::from(BWRAP));
    assert_eq!(find_bwrap(Some(OsStr::new("relative"))), usual);
    assert_eq!(find_bwrap(None), usual);
}

#[test]
fn the_own_agents_profile_covers_the_servers_folders() {
    let data = ide_core::testing::scratch("bwrap-server");
    let (server, tools, network) = (data.join("server"), data.join("mcp"), data.join("server-network"));
    std::fs::create_dir_all(&server).unwrap();
    std::fs::create_dir_all(&tools).unwrap();
    std::fs::write(&network, "").unwrap();
    let mut profile = Profile::writes_only(&[PathBuf::from("/w")]);
    profile.server = Some(data.to_path_buf());
    let args = strings(&profile);
    for folder in [&server, &tools] {
        assert!(
            at(&args, &["--tmpfs", text(folder), "--remount-ro", text(folder)]).is_some(),
            "{args:?}"
        );
    }
    assert!(
        at(&args, &["--ro-bind", "/dev/null", text(&network)]).is_some(),
        "{args:?}"
    );
}

#[test]
fn a_tool_folder_without_its_credential_file_yet_is_sealed_with_what_it_holds() {
    let scratch = ide_core::testing::scratch("bwrap-seal");
    let home = scratch.join("home");
    std::fs::create_dir_all(home.join(".cargo/bin")).unwrap();
    std::fs::create_dir_all(scratch.join("temp")).unwrap();
    let args = strings(&gate(&scratch.join("work"), &scratch.join("temp"), &home));
    let (cargo, bin) = (home.join(".cargo"), home.join(".cargo/bin"));
    let sealed = at(&args, &["--tmpfs", text(&cargo)]).unwrap_or(usize::MAX);
    let held = at(&args, &["--ro-bind-try", text(&bin), text(&bin)]);
    let closed = at(&args, &["--remount-ro", text(&cargo)]);
    assert!(held.is_some_and(|at| at > sealed) && closed > held, "{args:?}");
    assert!(
        !args.iter().any(|arg| arg.contains("credentials")),
        "a credential file written later finds no way in: {args:?}"
    );
}

#[test]
fn a_folder_that_cannot_be_sealed_starts_nothing() {
    let scratch = ide_core::testing::scratch("bwrap-unsealed");
    let home = scratch.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let cargo = home.join(".cargo");
    let profile = gate(&scratch.join("work"), &scratch.join("temp"), &home);
    assert!(
        profile.bwrap_args().is_ok(),
        "a folder that is not there has nothing to seal"
    );
    std::fs::create_dir(&cargo).unwrap();
    let mode = |mode| std::fs::set_permissions(&cargo, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    let error = profile.bwrap_args();
    mode(0o700);
    let error = error.unwrap_err();
    assert!(error.to_string().contains(".cargo"), "{error}");
}

/// Runs `script` with `sh` under `profile` through the `bwrap` this host has; `None` where it has none that runs.
#[cfg(target_os = "linux")]
fn run_under(profile: Profile, script: &str) -> Option<bool> {
    let launcher = launcher(std::env::var_os("PATH").as_deref())?;
    if !probe(&launcher).unwrap().status().is_ok_and(|status| status.success()) {
        return None;
    }
    let mut command = profile.launcher(&launcher).command(Path::new("/bin/sh")).unwrap();
    command.args(["-c", script]);
    Some(command.status().is_ok_and(|status| status.success()))
}

#[cfg(target_os = "linux")]
#[test]
fn under_bwrap_a_credential_file_written_after_the_start_stays_hidden() {
    let scratch = ide_core::testing::scratch("bwrap-late-credential");
    let home = scratch.join("home");
    std::fs::create_dir_all(home.join(".cargo/bin")).unwrap();
    std::fs::create_dir_all(scratch.join("work")).unwrap();
    std::fs::create_dir_all(scratch.join("temp")).unwrap();
    let profile = gate(&scratch.join("work"), &scratch.join("temp"), &home);
    let late = home.join(".cargo/credentials.toml");
    let mut command = match launcher(std::env::var_os("PATH").as_deref()) {
        Some(launcher) if probe(&launcher).unwrap().status().is_ok_and(|status| status.success()) => {
            profile.launcher(&launcher).command(Path::new("/bin/sh")).unwrap()
        }
        _ => return,
    };
    command.args([
        "-c",
        &format!(
            "test -d '{}' && test ! -e '{}'",
            home.join(".cargo/bin").display(),
            late.display()
        ),
    ]);
    std::fs::write(&late, "token = \"x\"").unwrap();
    assert!(
        command.status().unwrap().success(),
        "the tool stays readable, the late credential does not"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn under_bwrap_with_the_network_on_no_abstract_socket_outside_is_reached() {
    use std::os::linux::net::SocketAddrExt as _;
    if !super::super::landlock::available() {
        return;
    }
    let name = format!("dango-sandbox-test-{}", std::process::id());
    let address = std::os::unix::net::SocketAddr::from_abstract_name(name.as_bytes()).unwrap();
    let _listener = std::os::unix::net::UnixListener::bind_addr(&address).unwrap();
    let scratch = ide_core::testing::scratch("bwrap-abstract");
    let profile = Profile::writes_only(&[scratch.join("work")]).network(Network::On);
    let script = format!("python3 -c \"import socket; socket.socket(socket.AF_UNIX).connect('\\0{name}')\"");
    let outside = std::process::Command::new("/bin/sh").args(["-c", &script]).status();
    if !outside.is_ok_and(|status| status.success()) {
        return;
    }
    if let Some(reached) = run_under(profile, &script) {
        assert!(!reached, "the abstract socket of a process outside stays out of reach");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn under_bwrap_the_own_agent_writes_no_git_folder_and_reads_no_credential() {
    let scratch = ide_core::testing::scratch("bwrap-own-run");
    let (project, home) = (scratch.join("project"), scratch.join("home"));
    std::fs::create_dir_all(project.join(".git/hooks")).unwrap();
    std::fs::create_dir_all(home.join(".ssh")).unwrap();
    std::fs::write(home.join(".ssh/id_ed25519"), "secret").unwrap();
    std::fs::write(home.join(".netrc"), "machine x password y").unwrap();
    let profile = || Profile::own(std::slice::from_ref(&project), &home);
    let path = |p: &Path| p.display().to_string();
    let Some(made) = run_under(profile(), &format!("echo x > '{}'", path(&project.join("made")))) else {
        return;
    };
    assert!(made, "the project stays writable");
    for refused in [
        format!("echo x > '{}'", path(&project.join(".git/hooks/x"))),
        format!("cat '{}'", path(&home.join(".ssh/id_ed25519"))),
        format!("cat '{}' | grep -q password", path(&home.join(".netrc"))),
    ] {
        assert_eq!(run_under(profile(), &refused), Some(false), "{refused}");
    }
}
