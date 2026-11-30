use std::cell::Cell;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::time::{Duration, Instant};

use super::*;
use term_base::testing::scratch;

thread_local! {
    /// How often this thread forked, as `pthread_atfork` hears it; `posix_spawn` does not run those handlers.
    static FORKS: Cell<u32> = const { Cell::new(0) };
}

extern "C" fn count_fork() {
    FORKS.with(|forks| forks.set(forks.get() + 1));
}

fn launch(program: &str, args: &[&str], cwd: &Path) -> Launch {
    Launch {
        program: program.into(),
        args: args.iter().map(ToString::to_string).collect(),
        cwd: cwd.to_path_buf(),
        env: HashMap::new(),
    }
}

const SIZE: libc::winsize = libc::winsize {
    ws_row: 24,
    ws_col: 80,
    ws_xpixel: 0,
    ws_ypixel: 0,
};

/// Reads what the program writes until `done` holds for it or the program ended and its last output is in.
fn read_until(pty: &mut Pty, done: impl Fn(&str) -> bool) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut out = Vec::new();
    let mut buffer = [0u8; 4096];
    let mut ended = false;
    while Instant::now() < deadline {
        crate::sys::wait_readable(pty.file(), 20);
        let mut file = pty.file();
        while let Ok(read) = file.read(&mut buffer) {
            if read == 0 {
                break;
            }
            out.extend_from_slice(&buffer[..read]);
        }
        let text = String::from_utf8_lossy(&out).into_owned();
        if done(&text) || ended {
            return text;
        }
        ended = pty.exit_status().is_some();
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn run(launch: &Launch) -> (String, ExitStatus) {
    let mut pty = spawn(launch, &SIZE).expect("the program starts");
    let out = read_until(&mut pty, |_| false);
    let status = pty.exit_status().expect("the program ended");
    (out, status)
}

#[test]
fn starting_a_program_does_not_fork_the_app() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: The handler only counts on the forking thread, which is all an atfork handler may do.
    ONCE.call_once(|| unsafe {
        libc::pthread_atfork(Some(count_fork), None, None);
    });
    let before = FORKS.with(Cell::get);
    let (out, status) = run(&launch("/bin/echo", &["started"], Path::new("/")));
    assert!(out.contains("started"), "{out:?}");
    assert!(status.success());
    assert_eq!(FORKS.with(Cell::get), before, "the app forked to start the program");
}

#[test]
fn the_program_leads_a_session_of_its_own_with_the_terminal_as_its_controlling_one() {
    let script = "exec 3</dev/tty && echo controlling; read answer; echo got-$answer";
    let mut pty = spawn(&launch("/bin/sh", &["-c", script], Path::new("/")), &SIZE).expect("sh starts");
    let out = read_until(&mut pty, |out| out.contains("controlling"));
    assert!(out.contains("controlling"), "/dev/tty did not open: {out:?}");
    let pid = libc::pid_t::try_from(pty.pid()).expect("a pid");
    // SAFETY: getsid and getpgid only read the state of a live child.
    let (session, group) = unsafe { (libc::getsid(pid), libc::getpgid(pid)) };
    assert_eq!((session, group), (pid, pid), "it leads its session and process group");
    assert_eq!(
        crate::sys::foreground_group(pty.file()),
        Some(pid),
        "its group is the terminal's in front"
    );
    let mut file = pty.file();
    std::io::Write::write_all(&mut file, b"yes\n").expect("the answer goes in");
    assert!(read_until(&mut pty, |out| out.contains("got-yes")).contains("got-yes"));
}

#[test]
fn the_program_starts_with_default_signals_and_none_blocked() {
    // SAFETY: An empty set made by sigemptyset, then one signal added; both calls write only `blocked`.
    let mut blocked: libc::sigset_t = unsafe { std::mem::zeroed() };
    // SAFETY: As above; pthread_sigmask changes only this test's thread, and the old mask comes back below.
    unsafe {
        libc::sigemptyset(&raw mut blocked);
        libc::sigaddset(&raw mut blocked, libc::SIGINT);
        libc::pthread_sigmask(libc::SIG_BLOCK, &raw const blocked, std::ptr::null_mut());
    }
    // Rust ignores SIGPIPE in the app, and this thread blocks SIGINT; the program must have neither.
    let pipe = run(&launch(
        "/bin/sh",
        &["-c", "kill -PIPE $$; echo survived"],
        Path::new("/"),
    ));
    let interrupt = run(&launch(
        "/bin/sh",
        &["-c", "kill -INT $$; echo survived"],
        Path::new("/"),
    ));
    // SAFETY: Unblocks what was blocked above, on the same thread.
    unsafe {
        libc::pthread_sigmask(libc::SIG_UNBLOCK, &raw const blocked, std::ptr::null_mut());
    }
    assert_eq!(pipe.1.signal(), Some(libc::SIGPIPE), "{pipe:?}");
    assert_eq!(interrupt.1.signal(), Some(libc::SIGINT), "{interrupt:?}");
}

#[test]
fn the_program_starts_in_its_folder_or_in_the_apps_where_that_went_away() {
    let dir = scratch("pty-cwd");
    let real = dir.canonicalize().expect("the folder exists");
    let (out, status) = run(&launch("/bin/pwd", &["-P"], &dir));
    assert!(status.success());
    assert_eq!(out.trim(), real.to_string_lossy());
    let (out, status) = run(&launch("/bin/pwd", &["-P"], &dir.join("gone")));
    assert!(status.success(), "a missing folder does not fail the start");
    let app = std::env::current_dir()
        .expect("the app's folder")
        .canonicalize()
        .expect("it exists");
    assert_eq!(out.trim(), app.to_string_lossy());
}

#[test]
fn the_program_gets_its_variables_on_top_of_the_apps_and_is_found_on_their_path() {
    let dir = scratch("pty-env");
    let mut env = launch("env", &[], &dir);
    env.env.insert("PATH".into(), "/nowhere:/usr/bin".into());
    env.env.insert("TERM_PTY_TEST".into(), "yes".into());
    let (out, status) = run(&env);
    assert!(status.success(), "{out:?}");
    assert!(
        out.lines().any(|line| line.trim_end() == "TERM_PTY_TEST=yes"),
        "{out:?}"
    );
    assert!(
        out.lines().any(|line| line.trim_end() == "PATH=/nowhere:/usr/bin"),
        "{out:?}"
    );
    let inherited = std::env::vars().find(|(name, value)| name != "PATH" && !value.contains('\n'));
    if let Some((name, value)) = inherited {
        assert!(
            out.lines().any(|line| line.trim_end() == format!("{name}={value}")),
            "{name} is not inherited: {out:?}"
        );
    }
    let mut missing = launch("no-such-program-anywhere", &[], &dir);
    missing.env.insert("PATH".into(), "/usr/bin:/bin".into());
    let error = spawn(&missing, &SIZE).err().expect("a missing program does not start");
    assert!(error.to_string().contains("could not start"), "{error}");
}

#[test]
fn a_script_without_an_interpreter_line_runs_in_sh() {
    let dir = scratch("pty-script");
    let script = dir.join("plain");
    std::fs::write(&script, "echo plain-$((40 + 2))\n").expect("the script is written");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("it may run");
    let (out, status) = run(&launch(&script.to_string_lossy(), &[], &dir));
    assert!(status.success(), "{out:?}");
    assert!(out.contains("plain-42"), "{out:?}");
}

#[test]
fn only_the_terminal_reaches_the_program_of_the_apps_descriptors() {
    let dir = scratch("pty-fds");
    let leak = dir.join("leak");
    let file = std::fs::File::create(&leak).expect("a file opens");
    // SAFETY: Duplicates a descriptor `file` keeps open to one far above any sh uses, without close-on-exec, as a
    // library that opens files without it leaves them.
    let fd = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_DUPFD, 300) };
    assert!(fd >= 300, "{}", io::Error::last_os_error());
    // SAFETY: Takes over the duplicate made above, which nothing else owns.
    let leaked = unsafe { OwnedFd::from_raw_fd(fd) };
    let check = format!("if [ -e /dev/fd/{fd} ]; then echo inherited; else echo closed; fi");
    let (out, _) = run(&launch("/bin/sh", &["-c", &check], &dir));
    drop((leaked, file));
    assert!(out.contains("closed"), "{out:?}");
}

#[test]
#[ignore = "a timing budget (O68), run by make perf on an idle Mac"]
fn budget_starting_a_program_costs_the_app_no_copy_of_its_memory() {
    // Touched memory in as many regions as an AppKit app has, each of which fork copies into the child's map.
    let ballast: Vec<Vec<u8>> = (0..4000)
        .map(|at| vec![u8::try_from(at % 251).unwrap_or(1); 1 << 17])
        .collect();
    let mut spawned = Vec::new();
    let mut forked = Vec::new();
    for _ in 0..10 {
        let started = Instant::now();
        let pty = spawn(&launch("/usr/bin/true", &[], Path::new("/")), &SIZE).expect("true starts");
        spawned.push(started.elapsed());
        drop(pty);
        let mut command = std::process::Command::new("/usr/bin/true");
        // SAFETY: An empty closure between fork and exec, which only makes std fork instead of posix_spawn.
        unsafe { std::os::unix::process::CommandExt::pre_exec(&mut command, || Ok(())) };
        let started = Instant::now();
        let mut child = command.spawn().expect("true starts");
        forked.push(started.elapsed());
        let _ = child.wait();
    }
    std::hint::black_box(&ballast);
    term_base::perf::durations("term-session: starting a program in a PTY", &spawned);
    term_base::perf::durations("term-session: fork and exec, for comparison", &forked);
    spawned.sort();
    forked.sort();
    eprintln!("median: posix_spawn {:?}, fork {:?}", spawned[5], forked[5]);
    assert!(
        spawned[5] < forked[5],
        "posix_spawn {:?} against fork {:?}",
        spawned[5],
        forked[5]
    );
}
