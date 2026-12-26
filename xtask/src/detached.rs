//! `cargo xtask deploy --background`: the deploy in a session of its own, so it outlives the terminal or agent that
//! started it, with the time since its start before each line of target/deploy.log and a notification at its end.

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use ide_product::NAME;

use crate::*;

/// The flag of the process that runs the deploy and keeps its log.
pub(crate) const WORKER: &str = "--background-worker";

/// The flag of the deploy that `work` starts, which holds the lock for it.
pub(crate) const HELD: &str = "--lock-held";

/// How long the deploy may print nothing before a notification says so; the link of one processor's program takes ten
/// minutes in silence.
const SILENCE: Duration = Duration::from_secs(20 * 60);

fn log_file() -> PathBuf {
    target_dir().join("deploy.log")
}

/// Starts the deploy with the flags `given` and returns at once.
pub(crate) fn start(given: &[&str]) -> Result<(), String> {
    drop(locked()?);
    let log = log_file();
    files::write(&log, "")?;
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    // macOS has no setsid program, and its perl reaches the call; exec keeps the process id.
    let mut worker = Command::new("/usr/bin/perl");
    worker
        .args(["-MPOSIX=setsid", "-e", "setsid() >= 0 or die; exec @ARGV or die"])
        .arg(program)
        .args(["deploy", WORKER])
        .args(given)
        .current_dir(root())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let worker = worker.spawn().map_err(|e| format!("{worker:?}: {e}"))?;
    println!(
        "deploying in process {}; follow it with `tail -f {}`, whose last line starts with \"deploy: \"",
        worker.id(),
        log.display()
    );
    Ok(())
}

/// The lock a running deploy holds.
fn locked() -> Result<File, String> {
    lock(&target_dir().join("deploy.lock"))
}

/// The lock for a deploy started in the terminal; `None` where the process that started this one holds it.
pub(crate) fn lock_unless(held: bool) -> Result<Option<File>, String> {
    (!held).then(locked).transpose()
}

fn lock(path: &Path) -> Result<File, String> {
    let file = File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    file.try_lock().map_err(|_| {
        format!(
            "a deploy is already running; {} shows it, unless it runs in a terminal",
            log_file().display()
        )
    })?;
    Ok(file)
}

/// Runs the deploy and keeps its log, in the process `start` left behind.
pub(crate) fn work(given: &[&str]) -> Result<(), String> {
    let lock = locked()?;
    let path = log_file();
    let mut log = File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut deploy = Command::new("caffeinate");
    deploy
        .arg("-i")
        .arg(std::env::current_exe().map_err(|e| e.to_string())?)
        .args(["deploy", HELD])
        .args(given)
        .stdin(Stdio::null());
    let result = logged(&mut deploy, &mut log, SILENCE, &mut |text| notify(text));
    let last = last_line(&result);
    writeln!(log, "{last}").map_err(|e| e.to_string())?;
    notify(&last);
    drop(lock);
    result.map(drop)
}

fn last_line(result: &Result<Duration, String>) -> String {
    match result {
        Ok(took) => format!("deploy: done after {}", clock(*took)),
        Err(error) => format!("deploy: failed: {error}"),
    }
}

/// Runs `command` with everything it prints in `log`, each line after the time since the start, and calls `silent`
/// once for each stretch of `patience` without a line.
fn logged(
    command: &mut Command,
    log: &mut impl Write,
    patience: Duration,
    silent: &mut dyn FnMut(&str),
) -> Result<Duration, String> {
    let started = Instant::now();
    let (reader, writer) = std::io::pipe().map_err(|e| e.to_string())?;
    command
        .stdout(writer.try_clone().map_err(|e| e.to_string())?)
        .stderr(writer);
    let mut child = command.spawn().map_err(|e| format!("{command:?}: {e}"))?;
    // The command keeps the pipe's writing ends, whose last copy has to close for the reader to end.
    command.stdout(Stdio::null()).stderr(Stdio::null());
    let (send, lines) = mpsc::channel();
    let reading = std::thread::spawn(move || {
        for line in BufReader::new(reader).split(b'\n').map_while(Result::ok) {
            if send.send(String::from_utf8_lossy(&line).into_owned()).is_err() {
                break;
            }
        }
    });
    let mut told = false;
    loop {
        match lines.recv_timeout(patience) {
            Ok(line) => {
                told = false;
                writeln!(log, "{} {line}", clock(started.elapsed())).map_err(|e| e.to_string())?;
            }
            Err(RecvTimeoutError::Timeout) if !told => {
                told = true;
                silent(&format!("deploy: no output for {} minutes", patience.as_secs() / 60));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    reading.join().map_err(|_| "reading the deploy's output panicked")?;
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() {
        Ok(started.elapsed())
    } else {
        Err(format!("{status} after {}", clock(started.elapsed())))
    }
}

fn clock(time: Duration) -> String {
    format!("{:02}:{:02}", time.as_secs() / 60, time.as_secs() % 60)
}

/// Shows `text` as a notification where terminal-notifier is installed; the log says the same either way.
fn notify(text: &str) {
    let _ = Command::new("terminal-notifier")
        .args(["-title", NAME, "-message", text])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_gets_its_time_and_a_failure_its_status() {
        let mut log = Vec::new();
        let mut command = Command::new("sh");
        command.args(["-c", "echo one; echo two >&2; exit 3"]);
        let failed = logged(&mut command, &mut log, SILENCE, &mut |_| {}).unwrap_err();
        assert_eq!(failed, "exit status: 3 after 00:00");
        assert_eq!(String::from_utf8(log).unwrap(), "00:00 one\n00:00 two\n");
    }

    #[test]
    fn silence_is_told_once() {
        let mut told = Vec::new();
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 0.5"]);
        let patience = Duration::from_millis(50);
        logged(&mut command, &mut Vec::new(), patience, &mut |text| {
            told.push(text.to_string())
        })
        .unwrap();
        assert_eq!(told, ["deploy: no output for 0 minutes"]);
    }

    #[test]
    fn the_clock_counts_minutes_past_the_hour() {
        assert_eq!(clock(Duration::from_secs(3723)), "62:03");
    }

    #[test]
    fn a_deploy_whose_worker_holds_the_lock_takes_none() {
        assert!(lock_unless(true).unwrap().is_none());
    }

    #[test]
    fn one_deploy_holds_the_lock_and_the_log_ends_with_how_it_went() {
        let path = std::env::temp_dir().join(format!("deploy-lock-{}", std::process::id()));
        let held = lock(&path).unwrap();
        assert!(lock(&path).unwrap_err().contains("deploy.log"));
        // A process another test starts meanwhile holds a copy of the file until it runs its program.
        held.unlock().unwrap();
        assert!(lock(&path).is_ok());
        assert!(lock(&path.join("below")).is_err(), "no such folder");
        std::fs::remove_file(&path).unwrap();
        assert_eq!(last_line(&Ok(Duration::from_secs(61))), "deploy: done after 01:01");
        assert_eq!(last_line(&Err("red".into())), "deploy: failed: red");
    }
}
