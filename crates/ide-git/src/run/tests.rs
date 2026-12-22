use super::*;

#[test]
fn the_environment_loses_repository_pointers_and_gains_no_prompts() {
    let prepared = prepared(vec![
        ("PATH".into(), "/usr/bin".into()),
        ("GIT_DIR".into(), "/elsewhere".into()),
        ("LANGUAGE".into(), "de".into()),
        ("GIT_TERMINAL_PROMPT".into(), "1".into()),
        ("SSH_AUTH_SOCK".into(), "/tmp/agent".into()),
    ]);
    let get = |name: &str| {
        prepared
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.to_string_lossy().into_owned())
    };
    assert_eq!(get("GIT_DIR"), None);
    assert_eq!(get("LANGUAGE"), None);
    assert_eq!(get("GIT_TERMINAL_PROMPT").as_deref(), Some("0"));
    assert_eq!(get("SSH_AUTH_SOCK").as_deref(), Some("/tmp/agent"));
    assert_eq!(prepared.iter().filter(|(k, _)| k == "GIT_TERMINAL_PROMPT").count(), 1);
}

#[test]
fn the_label_names_the_subcommand() {
    let args: Vec<OsString> = ["-c", "core.quotepath=false", "--no-optional-locks", "status", "-z"]
        .iter()
        .map(OsString::from)
        .collect();
    assert_eq!(label(Path::new("/usr/bin/git"), &args), "git status");
}

#[test]
fn output_beyond_the_limit_is_flagged() {
    let mut out = Limited::new(4);
    out.push(b"0123456789");
    assert!(out.overflow);
    assert_eq!(out.kept, b"0123");
    let mut out = Limited::new(4);
    out.push(b"0123");
    assert_eq!((out.kept.as_slice(), out.overflow), (&b"0123"[..], false));
}

#[test]
fn what_is_kept_past_the_limit_has_no_gap() {
    let mut out = Limited::new(6);
    for chunk in [&b"0123"[..], b"456789", b"ab"] {
        out.push(chunk);
    }
    assert!(out.overflow);
    assert_eq!(
        out.kept, b"012345",
        "the start of the output, not pieces from either side of a gap"
    );
}

#[test]
fn standard_error_is_split_at_carriage_returns_and_line_ends() {
    let mut errors = Errors::new(1024);
    let mut segments = Vec::new();
    let mut progress = |s: &str| segments.push(s.to_string());
    for chunk in [&b"Counting:  50% (1/2)\rCount"[..], b"ing: 100% (2/2), done.\nlast"] {
        errors.push(chunk, Some(&mut progress));
    }
    errors.finish(Some(&mut progress));
    assert_eq!(
        segments,
        ["Counting:  50% (1/2)", "Counting: 100% (2/2), done.", "last"]
    );
    assert_eq!(
        errors.tail.text(),
        "Counting:  50% (1/2)\rCounting: 100% (2/2), done.\nlast"
    );
}

#[test]
fn a_call_without_cancel_or_limit_waits_as_long_as_it_takes() {
    let dir = std::env::temp_dir();
    let cancel = Cancel::new();
    let unlimited = Call::new(&dir, ["status"], Policy::Trusted).unlimited();
    assert_eq!(next_look(&unlimited, None, false), None);
    let cancellable = Call::new(&dir, ["fetch"], Policy::Trusted).unlimited().cancel(&cancel);
    assert_eq!(next_look(&cancellable, None, false), Some(CANCEL_LOOK));
    let limited = Call::new(&dir, ["status"], Policy::Trusted);
    let soon = Instant::now() + Duration::from_secs(1);
    assert!(next_look(&limited, Some(soon), false).is_some_and(|d| d <= Duration::from_secs(1) && d > CANCEL_LOOK));
    assert_eq!(next_look(&limited, Some(Instant::now()), false), Some(Duration::ZERO));
    assert_eq!(
        next_look(&cancellable, None, true),
        None,
        "a stopped call only waits for the end"
    );
}

fn shell() -> Git {
    Git::new(&Supervisor::new(), vec![("PATH".into(), "/usr/bin:/bin".into())])
}

#[test]
fn a_call_feeds_its_input_and_reads_both_outputs_on_the_calling_thread() {
    let dir = std::env::temp_dir();
    let mut heard = Vec::new();
    let mut progress = |s: &str| heard.push(s.to_string());
    let call = Call::new(&dir, ["-c", "cat; echo 'half\rdone' >&2; exit 3"], Policy::Trusted)
        .input(b"given".to_vec())
        .progress(&mut progress);
    let output = shell().run_program(Path::new("/bin/sh"), call).unwrap();
    assert_eq!((output.code, output.stdout.as_slice()), (3, &b"given"[..]));
    assert_eq!(output.stderr, "half\rdone\n");
    assert_eq!(heard, ["half", "done"]);
}

#[test]
fn a_call_past_its_limit_is_stopped() {
    let dir = std::env::temp_dir();
    let mut call = Call::new(&dir, ["-c", "sleep 30"], Policy::Trusted);
    call.timeout = Some(Duration::from_millis(200));
    let started = Instant::now();
    let result = shell().run_program(Path::new("/bin/sh"), call);
    assert!(matches!(result, Err(Error::TimedOut)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_cancelled_call_ends_soon() {
    let dir = ide_core::testing::scratch("git-cancel");
    let cancel = Cancel::new();
    let later = cancel.clone();
    let marker = dir.join("started");
    let canceller = std::thread::spawn(move || {
        ide_core::testing::eventually(Duration::from_secs(10), "the call started", || marker.exists());
        later.cancel();
    });
    let started = Instant::now();
    let result = shell().run_program(
        Path::new("/bin/sh"),
        Call::new(&dir, ["-c", "touch started; sleep 30"], Policy::Trusted)
            .unlimited()
            .cancel(&cancel),
    );
    assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(20));
    canceller.join().unwrap();
}

/// Ends the sleeper whose number `text` holds, which a test's script left behind.
fn kill(text: &str) {
    let pid = text.trim();
    if !pid.is_empty() {
        let dir = std::env::temp_dir();
        let _ = shell().run_program(Path::new("/bin/kill"), Call::new(&dir, ["-9", pid], Policy::Trusted));
    }
}

#[test]
fn a_call_whose_grandchild_keeps_its_pipes_open_ends_soon_after_git() {
    let dir = std::env::temp_dir();
    let started = Instant::now();
    let output = shell()
        .run_program(
            Path::new("/bin/sh"),
            Call::new(&dir, ["-c", "sleep 30 & echo $!; echo done >&2"], Policy::Trusted).unlimited(),
        )
        .unwrap();
    let elapsed = started.elapsed();
    kill(&output.text());
    assert_eq!(output.code, 0);
    assert_eq!(output.stderr, "done\n");
    assert!(elapsed < AFTERMATH + Duration::from_secs(5), "{elapsed:?}");
}

#[test]
fn a_stopped_call_gives_up_pipes_a_grandchild_in_another_process_group_holds() {
    let scratch = ide_core::testing::scratch("git-grandchild");
    std::fs::create_dir_all(scratch.path()).unwrap();
    let pidfile = scratch.join("pid");
    let script = r#"/usr/bin/perl -e 'setpgrp(0, 0); open(my $f, ">", $ARGV[0]) or die; print $f $$; close $f; sleep 30' "$0" & wait"#;
    let cancel = Cancel::new();
    let later = cancel.clone();
    let written = pidfile.clone();
    let canceller = std::thread::spawn(move || {
        ide_core::testing::eventually(Duration::from_secs(10), "the grandchild's pid", || {
            std::fs::read_to_string(&written).is_ok_and(|pid| !pid.is_empty())
        });
        later.cancel();
    });
    let started = Instant::now();
    let arg = pidfile.to_string_lossy().into_owned();
    let result = shell().run_program(
        Path::new("/bin/sh"),
        Call::new(scratch.path(), ["-c", script, arg.as_str()], Policy::Trusted)
            .unlimited()
            .cancel(&cancel),
    );
    let elapsed = started.elapsed();
    canceller.join().unwrap();
    kill(&std::fs::read_to_string(&pidfile).unwrap_or_default());
    assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
    assert!(elapsed < Duration::from_secs(10) + AFTERMATH, "{elapsed:?}");
}

#[test]
fn failures_are_sorted_by_what_git_said() {
    let output = |stderr: &str| Output {
        code: 128,
        stdout: Vec::new(),
        stderr: stderr.into(),
        stderr_truncated: false,
        command: "git fetch".into(),
        dir: PathBuf::from("/r"),
        trace: None,
    };
    assert!(matches!(
        failure(&output(
            "fatal: could not read Username for 'https://x': terminal prompts disabled"
        )),
        Error::AuthFailed { .. }
    ));
    assert!(matches!(
        failure(&output("ssh: Could not resolve hostname x")),
        Error::Network { .. }
    ));
    assert!(matches!(
        failure(&output(
            "fatal: not a git repository (or any of the parent directories): .git"
        )),
        Error::NotARepository { .. }
    ));
    assert!(matches!(
        failure(&output("fatal: something else")),
        Error::Failed { code: Some(128), .. }
    ));
}

#[test]
fn input_git_did_not_take_in_full_fails_a_call_that_exited_with_zero() {
    let dir = std::env::temp_dir();
    let input = vec![b'x'; 4 * 1024 * 1024];
    let partial = Call::new(&dir, ["-c", "head -c 10 >/dev/null; echo applied"], Policy::Trusted).input(input.clone());
    let result = shell().run_program(Path::new("/bin/sh"), partial);
    assert!(
        matches!(&result, Err(Error::Io(error)) if error.kind() == io::ErrorKind::UnexpectedEof),
        "{result:?}"
    );
    let closed = Call::new(&dir, ["-c", "exec 0<&-; echo applied"], Policy::Trusted).input(input.clone());
    assert!(matches!(
        shell().run_program(Path::new("/bin/sh"), closed),
        Err(Error::Io(_))
    ));
    let refused = Call::new(&dir, ["-c", "exec 0<&-; echo refused >&2; exit 1"], Policy::Trusted).input(input);
    let output = shell().run_program(Path::new("/bin/sh"), refused).unwrap();
    assert_eq!(
        (output.code, output.stderr.as_str()),
        (1, "refused\n"),
        "a failing git says why in its own words"
    );
}

#[test]
fn output_past_the_limit_stops_git_and_fails_whatever_its_exit_code() {
    let dir = std::env::temp_dir();
    let mut out = Limited::new(4);
    out.push(b"01234");
    assert!(out.overflow);
    let started = Instant::now();
    let script = format!("head -c {} /dev/zero; exit 1", STDOUT_LIMIT + 1);
    let result = shell().run_program(
        Path::new("/bin/sh"),
        Call::new(&dir, ["-c", script.as_str()], Policy::Trusted),
    );
    assert!(matches!(result, Err(Error::OutputTooLarge)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(60));
}

#[test]
fn diagnostics_past_their_limit_are_marked_as_cut() {
    let dir = std::env::temp_dir();
    let script =
        "i=0; while [ $i -lt 9000 ]; do echo \"warning $i\" >&2; i=$((i+1)); done; echo 'fatal: the end' >&2; exit 2";
    let output = shell()
        .run_program(Path::new("/bin/sh"), Call::new(&dir, ["-c", script], Policy::Trusted))
        .unwrap();
    assert!(output.stderr_truncated);
    assert!(output.stderr.len() <= STDERR_LIMIT);
    assert!(output.stderr.ends_with("fatal: the end\n"));
    assert!(output.said().starts_with("…\nwarning "), "{}", &output.said()[..40]);
    let short = shell()
        .run_program(
            Path::new("/bin/sh"),
            Call::new(&dir, ["-c", "echo short >&2"], Policy::Trusted),
        )
        .unwrap();
    assert!(!short.stderr_truncated);
    assert_eq!(short.said(), "short\n");
}
