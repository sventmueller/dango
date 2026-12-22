use super::*;

fn run(supervisor: &Supervisor, limits: Limits) -> Run<'_> {
    Run {
        supervisor,
        limits,
        cancel: None,
    }
}

fn sh(script: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", script]).env_clear().env("PATH", "/usr/bin:/bin");
    command
}

fn quick(deadline: Duration) -> Limits {
    Limits::new(deadline)
}

/// Ends the process whose number `pid` holds, which a test's script left behind.
fn kill(pid: &str) {
    if let Ok(pid) = pid.trim().parse::<libc::pid_t>() {
        // SAFETY: kill only sends a signal, to the process a test's script started and wrote the number of.
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
}

/// Whether the process numbered `pid` still runs.
fn alive(pid: &str) -> bool {
    // SAFETY: Signal 0 only asks whether the process exists; nothing is delivered.
    pid.trim()
        .parse::<libc::pid_t>()
        .is_ok_and(|pid| pid > 1 && unsafe { libc::kill(pid, 0) } == 0)
}

#[test]
fn input_larger_than_a_pipe_goes_in_and_comes_back_whole() {
    let supervisor = Supervisor::new();
    let input: Vec<u8> = (0..=250u8).cycle().take(4 * 1024 * 1024).collect();
    let finished = run(&supervisor, quick(Duration::from_secs(30)))
        .command(Command::new("/bin/cat"), Kind::Tool, "cat", Some(input.clone()))
        .unwrap();
    assert!(finished.succeeded());
    assert!(finished.stdout == input, "cat gave back what it got");
    assert_eq!(
        finished.stderr,
        Diagnostics {
            text: String::new(),
            truncated: false
        }
    );
}

#[test]
fn input_cut_short_fails_the_run_even_with_exit_code_zero() {
    let supervisor = Supervisor::new();
    let input = vec![b'x'; 4 * 1024 * 1024];
    let result = run(&supervisor, quick(Duration::from_secs(30))).command(
        sh("head -c 10 >/dev/null; echo partial"),
        Kind::Tool,
        "partial",
        Some(input),
    );
    assert!(matches!(result, Err(Failure::Input(_))), "{result:?}");
}

#[test]
fn input_closed_at_once_fails_the_run_even_with_exit_code_zero() {
    let supervisor = Supervisor::new();
    let input = vec![b'x'; 1024 * 1024];
    let result = run(&supervisor, quick(Duration::from_secs(30))).command(
        sh("exec 0<&-; echo formatted"),
        Kind::Tool,
        "closed",
        Some(input),
    );
    let Err(Failure::Input(error)) = result else {
        panic!("{result:?}")
    };
    assert!(
        matches!(error.kind(), io::ErrorKind::BrokenPipe | io::ErrorKind::UnexpectedEof),
        "{error:?}"
    );
}

#[test]
fn output_beyond_the_limit_stops_the_program_and_gives_nothing() {
    let supervisor = Supervisor::new();
    let limits = Limits {
        stdout: 64 * 1024,
        ..quick(Duration::from_secs(30))
    };
    let started = Instant::now();
    let result = run(&supervisor, limits).command(Command::new("/usr/bin/yes"), Kind::Tool, "yes", None);
    assert!(
        matches!(result, Err(Failure::TooLarge { limit }) if limit == 64 * 1024),
        "{result:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "stopped, not read to its end"
    );
    ide_core::testing::eventually(Duration::from_secs(5), "the stopped program is still listed", || {
        supervisor.running().is_empty()
    });
    let exact = run(&supervisor, Limits { stdout: 4, ..limits })
        .command(sh("printf 1234"), Kind::Tool, "exact", None)
        .unwrap();
    assert_eq!(exact.stdout, b"1234", "output of just the limit is whole");
}

#[test]
fn diagnostics_beyond_their_limit_are_cut_and_say_so_while_the_output_stays_whole() {
    let supervisor = Supervisor::new();
    let limits = Limits {
        stderr: 1024,
        ..quick(Duration::from_secs(30))
    };
    let script = "i=0; while [ $i -lt 200 ]; do echo \"warning $i\" >&2; i=$((i+1)); done; echo last >&2; echo out";
    let finished = run(&supervisor, limits)
        .command(sh(script), Kind::Tool, "noisy", None)
        .unwrap();
    assert!(finished.succeeded());
    assert_eq!(finished.stdout, b"out\n");
    assert!(finished.stderr.truncated);
    assert!(finished.stderr.text.len() <= 1024);
    assert!(finished.stderr.text.starts_with("warning "), "kept from a whole line");
    assert!(finished.stderr.text.ends_with("last\n"));
    let quiet = run(&supervisor, limits)
        .command(sh("echo said >&2; exit 2"), Kind::Tool, "quiet", None)
        .unwrap();
    assert_eq!(
        (quiet.ending, quiet.stderr.text.as_str(), quiet.stderr.truncated),
        (Ending::Code(2), "said\n", false)
    );
}

#[test]
fn a_grandchild_in_the_group_that_holds_a_pipe_is_ended_soon_after_the_program() {
    let supervisor = Supervisor::new();
    let started = Instant::now();
    let finished = run(&supervisor, quick(Duration::from_secs(30)))
        .command(sh("sleep 30 & echo $!"), Kind::Tool, "grandchild", None)
        .unwrap();
    let elapsed = started.elapsed();
    let pid = String::from_utf8_lossy(&finished.stdout).into_owned();
    assert!(finished.succeeded());
    assert!(elapsed < AFTERMATH + GRACE + Duration::from_secs(5), "{elapsed:?}");
    ide_core::testing::eventually(Duration::from_secs(5), "the grandchild still runs", || !alive(&pid));
    kill(&pid);
}

#[test]
fn a_grandchild_outside_the_group_that_holds_a_pipe_holds_the_run_only_until_its_deadline() {
    let scratch = ide_core::testing::scratch("complete-grandchild");
    std::fs::create_dir_all(scratch.path()).unwrap();
    let pidfile = scratch.join("pid");
    let script = r#"/usr/bin/perl -e 'setpgrp(0, 0); open(my $f, ">", $ARGV[0]) or die; print $f $$; close $f; sleep 30' "$0" & echo done"#;
    let mut command = sh(script);
    command.arg(&pidfile);
    let supervisor = Supervisor::new();
    let deadline = Duration::from_millis(1500);
    let started = Instant::now();
    let result = run(&supervisor, quick(deadline)).command(command, Kind::Tool, "held", None);
    let elapsed = started.elapsed();
    ide_core::testing::eventually(Duration::from_secs(10), "the grandchild wrote its number", || {
        std::fs::read_to_string(&pidfile).is_ok_and(|pid| !pid.is_empty())
    });
    kill(&std::fs::read_to_string(&pidfile).unwrap_or_default());
    assert!(
        matches!(result, Err(Failure::Timeout)),
        "an output that never closed is no whole output: {result:?}"
    );
    assert!(
        elapsed >= deadline && elapsed < deadline + Duration::from_secs(3),
        "{elapsed:?}"
    );
}

#[test]
fn a_program_past_its_deadline_or_cancelled_is_stopped_and_gone() {
    let supervisor = Supervisor::new();
    let started = Instant::now();
    let mut sleep = Command::new("/bin/sleep");
    sleep.arg("30");
    let result = run(&supervisor, quick(Duration::from_millis(300))).command(sleep, Kind::Tool, "sleep", None);
    assert!(matches!(result, Err(Failure::Timeout)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(5));
    ide_core::testing::eventually(Duration::from_secs(5), "the timed out program left the list", || {
        supervisor.running().is_empty()
    });
    let cancel = Cancel::new();
    let later = cancel.clone();
    let watched = supervisor.clone();
    let canceller = std::thread::spawn(move || {
        ide_core::testing::eventually(Duration::from_secs(10), "the program started", || {
            !watched.running().is_empty()
        });
        later.cancel();
    });
    let cancelled = Run {
        cancel: Some(&cancel),
        ..run(&supervisor, quick(Duration::from_secs(30)))
    };
    let result = cancelled.command(sh("cat; sleep 30"), Kind::Tool, "cat", Some(b"held".to_vec()));
    canceller.join().unwrap();
    assert!(matches!(result, Err(Failure::Cancelled)), "{result:?}");
    ide_core::testing::eventually(Duration::from_secs(5), "a stopped program is still listed", || {
        supervisor.running().is_empty()
    });
}

#[test]
fn a_program_that_cannot_start_says_so() {
    let supervisor = Supervisor::new();
    let result = run(&supervisor, quick(Duration::from_secs(5))).command(
        Command::new("/nonexistent/program"),
        Kind::Tool,
        "missing",
        None,
    );
    let Err(Failure::Start(error)) = result else {
        panic!("{result:?}")
    };
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}
