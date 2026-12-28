//! The time limit of a test run (E353): `cargo test` runs in a process group of its own with its output passed through
//! as it comes, and past the limit the whole group ends, the test binaries and whatever they started with it. The
//! report names the tests that started and did not finish; a test libtest reports as running over 60 seconds comes
//! out as a warning either way.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long a run of `cargo test` may take; `test-affected` builds first, under a limit of its own.
pub(crate) const LIMIT: Duration = Duration::from_secs(15 * 60);

/// How long the output may still come after the run ended, from a program it started that holds the pipes open.
const DRAIN: Duration = Duration::from_secs(5);

/// What libtest prints after a test's name once it has run for a minute.
const OVER_A_MINUTE: &str = " has been running for over 60 seconds";

/// Why a run did not pass.
#[derive(Debug, PartialEq)]
pub(crate) enum Stop {
    /// It ended on its own with a failure, as the message says.
    Failed(String),
    /// It ran past its limit and was ended, as the message says.
    Limit(String),
    /// A signal asked the task to end; the run was ended with it.
    Interrupted,
}

impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Stop::Failed(why) | Stop::Limit(why) => f.write_str(why),
            Stop::Interrupted => f.write_str("interrupted"),
        }
    }
}

/// `cargo test` as `cargo xtask limited-test` runs it: with `args` and the limit, for `make perf`.
pub(crate) fn limited_test(args: &[String]) -> Result<(), String> {
    let mut cargo = Command::new("cargo");
    cargo.arg("test").args(args).current_dir(crate::root());
    run(&mut cargo, LIMIT).map_err(|stop| stop.to_string())
}

/// Runs `cmd`, a `cargo test`, and ends it with everything it started once `limit` passed.
pub(crate) fn run(cmd: &mut Command, limit: Duration) -> Result<(), Stop> {
    run_naming(cmd, limit).map_err(|(stop, _)| stop)
}

/// `run`, whose error also has cargo's arguments for each test binary that failed.
pub(crate) fn run_naming(cmd: &mut Command, limit: Duration) -> Result<(), (Stop, Vec<String>)> {
    let progress = Arc::new(Mutex::new(Progress::default()));
    run_into(cmd, limit, &progress).map_err(|stop| {
        let mut progress = progress.lock().unwrap_or_else(PoisonError::into_inner);
        (stop, std::mem::take(&mut progress.failed))
    })
}

fn run_into(cmd: &mut Command, limit: Duration, progress: &Arc<Mutex<Progress>>) -> Result<(), Stop> {
    cmd.process_group(0).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| Stop::Failed(format!("{cmd:?}: {e}")))?;
    let (done, drained) = channel();
    for stream in [Stream::Out, Stream::Err] {
        let pipe: Option<Box<dyn Read + Send>> = match stream {
            Stream::Out => child.stdout.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
            Stream::Err => child.stderr.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
        };
        let (seen, done) = (progress.clone(), done.clone());
        let passed = std::thread::Builder::new()
            .name(format!("test output {stream:?}"))
            .spawn(move || {
                if let Some(pipe) = pipe {
                    pass(pipe, stream, &seen);
                }
                let _ = done.send(());
            });
        if let Err(e) = passed {
            end_group(&mut child);
            progress.lock().unwrap_or_else(PoisonError::into_inner).failed.clear();
            return Err(Stop::Failed(format!("passing on the output of {cmd:?}: {e}")));
        }
    }
    drop(done);
    #[cfg(target_os = "macos")]
    crate::interrupt::install();
    let ended = wait(&mut child, limit);
    #[cfg(target_os = "macos")]
    crate::interrupt::restore();
    settle(&drained);
    let mut progress = progress.lock().unwrap_or_else(PoisonError::into_inner);
    // Only a cargo that came to its own end ran every binary, so that those that failed are all that is left to run.
    if !matches!(&ended, Ended::Exited(status) if status.code().is_some()) {
        progress.failed.clear();
    }
    if !progress.slow.is_empty() {
        eprintln!("warning: tests over 60 s: {}", progress.slow.join(", "));
    }
    match ended {
        Ended::Exited(status) if status.success() => Ok(()),
        Ended::Exited(status) => Err(Stop::Failed(format!("cargo test failed: {status}"))),
        Ended::Interrupted => Err(Stop::Interrupted),
        Ended::Lost(e) => Err(Stop::Failed(format!("waiting for cargo test: {e}"))),
        Ended::Limit => Err(Stop::Limit(progress.report(limit))),
    }
}

enum Ended {
    Exited(ExitStatus),
    Limit,
    Interrupted,
    /// The wait itself failed; the run was ended.
    Lost(std::io::Error),
}

/// Waits for `child` until `limit` passed or a signal came, and ends its group in either case.
fn wait(child: &mut Child, limit: Duration) -> Ended {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ended::Exited(status),
            Ok(None) => {}
            Err(e) => {
                end_group(child);
                return Ended::Lost(e);
            }
        }
        #[cfg(target_os = "macos")]
        if crate::interrupt::check().is_err() {
            end_group(child);
            return Ended::Interrupted;
        }
        if started.elapsed() >= limit {
            end_group(child);
            return Ended::Limit;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Waits a while for both streams to end, which a program left running in the background may hold open.
fn settle(drained: &Receiver<()>) {
    let deadline = Instant::now() + DRAIN;
    for _ in 0..2 {
        let left = deadline.saturating_duration_since(Instant::now());
        if drained.recv_timeout(left).is_err() {
            return;
        }
    }
}

/// Kills the process group `child` leads, so the test binaries and their children end with it.
fn end_group(child: &mut Child) {
    let group = format!("-{}", child.id());
    let killed = Command::new("/bin/kill").args(["-KILL", "--", &group]).status();
    if !killed.is_ok_and(|status| status.success()) {
        let _ = child.kill();
    }
    let _ = child.wait();
}

/// Copies `pipe` to this process's stream of the same kind as it comes and hands it to `progress`.
fn pass(mut pipe: Box<dyn Read + Send>, stream: Stream, progress: &Mutex<Progress>) {
    let mut buffer = [0_u8; 8192];
    loop {
        let n = match pipe.read(&mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        let chunk = &buffer[..n];
        let _ = match stream {
            Stream::Out => std::io::stdout()
                .lock()
                .write_all(chunk)
                .and_then(|()| std::io::stdout().flush()),
            Stream::Err => std::io::stderr().lock().write_all(chunk),
        };
        progress
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .feed(stream, chunk);
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Stream {
    Out,
    Err,
}

/// What the output of a `cargo test` says about its tests so far.
#[derive(Debug, Default)]
pub(crate) struct Progress {
    /// The test binary that runs now, as cargo announced it.
    binary: String,
    /// The tests of that binary that started and did not finish yet.
    started: BTreeSet<String>,
    /// The test whose result the next line without a name gives, as with one test thread and `--nocapture`.
    last: Option<String>,
    /// Every test that ran over a minute, with its binary.
    pub(crate) slow: Vec<String>,
    /// cargo's arguments for each test binary and each crate's documentation tests that failed.
    failed: Vec<String>,
    /// The line each stream began and did not end yet.
    partial: [Vec<u8>; 2],
}

impl Progress {
    pub(crate) fn feed(&mut self, stream: Stream, bytes: &[u8]) {
        let at = stream as usize;
        self.partial[at].extend_from_slice(bytes);
        while let Some(end) = self.partial[at].iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.partial[at].drain(..=end).collect();
            self.line(String::from_utf8_lossy(&line).trim_end());
        }
    }

    fn line(&mut self, line: &str) {
        let trimmed = line.trim_start();
        let failure = line
            .split_once("error: test failed, to rerun pass `")
            .or_else(|| line.split_once("error: doctest failed, to rerun pass `"));
        if let Some((_, again)) = failure {
            self.failed.push(again.trim_end_matches('`').to_string());
        } else if let Some(binary) = trimmed.strip_prefix("Running ") {
            self.binary = binary.to_string();
        } else if trimmed.starts_with("Doc-tests ") {
            self.binary = trimmed.to_string();
        } else if trimmed.starts_with("running ") && (trimmed.ends_with(" tests") || trimmed.ends_with(" test")) {
            self.started.clear();
            self.last = None;
        } else if let Some(name) = line
            .strip_prefix("test ")
            .and_then(|rest| rest.strip_suffix(OVER_A_MINUTE))
        {
            self.started.insert(name.to_string());
            let named = self.named(name);
            self.slow.push(named);
        } else if let Some((name, outcome)) = test_line(line) {
            if finished(outcome) {
                self.started.remove(name);
                self.last = None;
            } else {
                self.started.insert(name.to_string());
                self.last = Some(name.to_string());
            }
        } else if finished(trimmed)
            && let Some(last) = self.last.take()
        {
            self.started.remove(&last);
        }
    }

    fn named(&self, test: &str) -> String {
        if self.binary.is_empty() {
            test.to_string()
        } else {
            format!("{test} ({})", self.binary)
        }
    }

    /// The tests that started and did not finish, a line libtest began and did not end included.
    pub(crate) fn unfinished(&self) -> Vec<String> {
        let mut started = self.started.clone();
        for partial in &self.partial {
            let line = String::from_utf8_lossy(partial);
            if let Some((name, outcome)) = test_line(line.trim_end())
                && !finished(outcome)
            {
                started.insert(name.to_string());
            }
        }
        started.iter().map(|test| self.named(test)).collect()
    }

    /// What to say of a run that `limit` ended.
    pub(crate) fn report(&self, limit: Duration) -> String {
        let minutes = limit.as_secs() / 60;
        let unfinished = self.unfinished();
        if unfinished.is_empty() {
            format!(
                "cargo test ran past its limit of {minutes} min and was ended; no test had started without \
                 finishing, so the build or the start of a test binary hung"
            )
        } else {
            format!(
                "cargo test ran past its limit of {minutes} min and was ended; started and not finished: {}",
                unfinished.join(", ")
            )
        }
    }
}

/// The name and outcome of a line of libtest about one test, the outcome empty while it runs.
fn test_line(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix("test ")?;
    if let Some((name, outcome)) = rest.split_once(" ... ") {
        return Some((name, outcome.trim()));
    }
    rest.strip_suffix(" ...").map(|name| (name, ""))
}

/// Whether `outcome` is a result libtest gives a test at its end.
fn finished(outcome: &str) -> bool {
    ["ok", "FAILED", "ignored", "bench:"]
        .iter()
        .any(|result| outcome.starts_with(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fed(text: &str) -> Progress {
        let mut progress = Progress::default();
        progress.feed(
            Stream::Err,
            b"     Running unittests src/lib.rs (target/debug/deps/ide_core-0a1b)\n",
        );
        progress.feed(Stream::Out, text.as_bytes());
        progress
    }

    #[test]
    fn tests_that_finished_are_not_named_and_those_running_over_a_minute_are() {
        let progress = fed(
            "\nrunning 4 tests\ntest a::quick ... ok\ntest a::broken ... FAILED\ntest a::skipped ... ignored, \
             slow\ntest a::stuck has been running for over 60 seconds\ntest a::late has been running for over 60 \
             seconds\ntest a::late ... ok\n",
        );
        assert_eq!(
            progress.unfinished(),
            ["a::stuck (unittests src/lib.rs (target/debug/deps/ide_core-0a1b))"]
        );
        assert_eq!(progress.slow.len(), 2);
        assert!(progress.slow[1].starts_with("a::late ("), "{:?}", progress.slow);
    }

    #[test]
    fn cargos_arguments_for_each_failed_binary_come_with_the_failure() {
        // Fed instead of printed by a program: a run of this test passes its output on, and the run around it would
        // take the lines for failures of its own.
        let mut progress = Progress::default();
        progress.feed(
            Stream::Err,
            b"error: test failed, to rerun pass `-p ide-core --lib`\n\
              error: doctest failed, to rerun pass `-p ide-core --doc`\n",
        );
        assert_eq!(progress.failed, ["-p ide-core --lib", "-p ide-core --doc"]);
    }

    #[test]
    fn with_one_thread_a_test_counts_as_started_from_its_unended_line() {
        let progress = fed("running 2 tests\ntest a::first ... ok\ntest a::hangs ... ");
        assert_eq!(progress.unfinished().len(), 1);
        assert!(progress.unfinished()[0].starts_with("a::hangs ("));
        let mut later = fed("running 1 test\ntest a::loud ... ");
        later.feed(Stream::Out, b"printed by the test\nok\n");
        assert!(later.unfinished().is_empty(), "{:?}", later.unfinished());
    }

    #[test]
    fn a_new_binary_starts_with_no_test_running_and_names_its_own() {
        let mut progress = fed("running 1 test\ntest a::stuck has been running for over 60 seconds\n");
        progress.feed(Stream::Err, b"   Doc-tests ide_core\n");
        progress.feed(Stream::Out, b"running 1 test\ntest src/lib.rs - b (line 3) ... ");
        assert_eq!(progress.unfinished(), ["src/lib.rs - b (line 3) (Doc-tests ide_core)"]);
    }

    #[test]
    fn the_report_names_the_unfinished_tests_or_says_that_none_had_started() {
        let progress = fed("running 1 test\ntest a::stuck has been running for over 60 seconds\n");
        let report = progress.report(Duration::from_secs(900));
        assert!(report.contains("15 min") && report.contains("a::stuck"), "{report}");
        assert!(Progress::default().report(LIMIT).contains("no test had started"));
    }

    #[test]
    fn a_run_past_its_limit_ends_with_every_process_of_its_group() {
        // The background child holds the pipe's writing end as its stdin; the pipe ends once every holder exited, a
        // zombie included, which `kill -0` would still count as running.
        let (mut reader, writer) = std::io::pipe().unwrap();
        let script = "echo 'running 1 test'; printf 'test a::hangs ... '; sleep 60 & wait";
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", script]).stdin(writer);
        let started = Instant::now();
        let stop = run(&mut cmd, Duration::from_secs(1)).unwrap_err();
        drop(cmd);
        assert!(started.elapsed() < Duration::from_secs(30));
        let Stop::Limit(report) = stop else { panic!("{stop:?}") };
        assert!(report.contains("a::hangs"), "{report}");
        let (ended, gone) = channel();
        std::thread::spawn(move || {
            let _ = ended.send(reader.read_to_end(&mut Vec::new()).is_ok());
        });
        assert_eq!(
            gone.recv_timeout(Duration::from_secs(10)),
            Ok(true),
            "the test's own child still runs"
        );
    }

    #[test]
    fn a_run_that_ends_in_time_gives_its_status() {
        assert_eq!(run(&mut Command::new("/usr/bin/true"), LIMIT), Ok(()));
        assert!(matches!(
            run(&mut Command::new("/usr/bin/false"), LIMIT),
            Err(Stop::Failed(_))
        ));
    }

    #[test]
    fn a_run_that_was_killed_names_no_binaries_to_repeat() {
        let progress = Arc::new(Mutex::new(Progress::default()));
        progress.lock().unwrap().failed.push("-p ide-core --lib".into());
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "kill -KILL $$"]);
        assert!(run_into(&mut cmd, LIMIT, &progress).is_err());
        assert!(
            progress.lock().unwrap().failed.is_empty(),
            "the binaries after it never ran, so repeating the failed ones proves nothing"
        );
    }
}
