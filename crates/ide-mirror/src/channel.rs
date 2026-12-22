//! A framed shell there (E208): one `/bin/sh` that stays open for many jobs, so a job costs no new session. A job's
//! script and input travel inside the command as base64 here-documents, since `dash` reads ahead and a program would
//! never see content written after its command (Stufe 0). The job runs in a process group of its own; its output goes
//! to a file there and comes back after a line that gives its exit code and length, so binary output needs no
//! escaping. A job that passes its deadline is ended through the other channel and its own channel closes, to open
//! anew for the next job.

use std::io::{self, Write};
use std::process::{ChildStdin, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use ide_core::{Cancel, LockIgnoringPoison};
use ide_process::{Kind, ProcessId, Supervisor};

use crate::Transport;

/// How long a new channel may take to say it is ready.
const OPEN_LIMIT: Duration = Duration::from_secs(30);
/// How long the base64 lines of a here-document are.
const LINE: usize = 76;
/// How much of the shell's output one read takes.
const CHUNK: usize = 64 * 1024;

/// What a job printed and how it ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Output {
    pub(crate) code: i32,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
}

/// One persistent shell there.
pub(crate) struct Channel {
    name: &'static str,
    transport: Arc<dyn Transport>,
    live: Mutex<Option<Live>>,
    /// The process there of the job that runs now, 0 for none; with `GROUP` set where it leads a group of its own.
    running: AtomicU32,
    /// The `PATH` the probe found, which every job takes over (E208).
    path: Mutex<Option<String>>,
}

const GROUP: u32 = 1 << 31;

struct Live {
    id: ProcessId,
    stdin: ChildStdin,
    output: Receiver<Vec<u8>>,
    pending: Vec<u8>,
    token: String,
}

impl Channel {
    pub(crate) fn new(name: &'static str, transport: Arc<dyn Transport>) -> Channel {
        Channel {
            name,
            transport,
            live: Mutex::new(None),
            running: AtomicU32::new(0),
            path: Mutex::new(None),
        }
    }

    /// Has every job from now on start with `path` as its `PATH`.
    pub(crate) fn keep_path(&self, path: &str) {
        *self.path.lock_ignoring_poison() = Some(path.to_string());
    }

    /// The `PATH` every job takes over, once the probe found it.
    pub(crate) fn kept_path(&self) -> Option<String> {
        self.path.lock_ignoring_poison().clone()
    }

    /// Runs `script` with `input` there, waiting at most `limit`; past it the job is ended through `other` and this
    /// channel closes.
    pub(crate) fn run(
        &self,
        script: &str,
        input: Option<&[u8]>,
        limit: Duration,
        other: &Channel,
    ) -> io::Result<Output> {
        self.run_until(script, input, limit, other, None)
    }

    /// `run`, which also ends the job as soon as `cancel` is cancelled, with `io::ErrorKind::Interrupted`.
    pub(crate) fn run_until(
        &self,
        script: &str,
        input: Option<&[u8]>,
        limit: Duration,
        other: &Channel,
        cancel: Option<&Cancel>,
    ) -> io::Result<Output> {
        let mut live = self.live.lock_ignoring_poison();
        if live.is_none() {
            *live = Some(self.open()?);
        }
        let Some(shell) = live.as_mut() else {
            return Err(io::Error::other("no shell"));
        };
        let deadline = Instant::now() + limit;
        let script = match self.path.lock_ignoring_poison().as_deref() {
            Some(path) => format!("PATH={};export PATH\n{script}", crate::scripts::quote(path)),
            None => script.to_string(),
        };
        let ends = Ends { deadline, cancel };
        let result = run_on(shell, &script, input, &ends, &self.running);
        if let Err(error) = &result {
            let running = self.running.swap(0, Ordering::SeqCst);
            let stopped = matches!(error.kind(), io::ErrorKind::TimedOut | io::ErrorKind::Interrupted);
            if stopped && running != 0 {
                other.end_job(running & !GROUP, running & GROUP != 0);
            }
            if let Some(shell) = live.take() {
                close(shell);
            }
        }
        self.running.store(0, Ordering::SeqCst);
        result
    }

    /// Ends the job `pid` there that passed its deadline on the other channel: through this channel if it is free, else
    /// through a session of its own.
    fn end_job(&self, pid: u32, group: bool) {
        let script = crate::scripts::kill(pid, group);
        if let Ok(mut live) = self.live.try_lock() {
            if live.is_none() {
                *live = self.open().ok();
            }
            if let Some(shell) = live.as_mut() {
                let ends = Ends::at(Instant::now() + Duration::from_secs(10));
                if run_on(shell, &script, None, &ends, &self.running).is_ok() {
                    return;
                }
                if let Some(shell) = live.take() {
                    close(shell);
                }
            }
        }
        let mut once = self.transport.shell();
        once.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        if let Ok(spawned) = Supervisor::global().spawn(once, Kind::Tool, self.label()) {
            if let Some(mut stdin) = spawned.stdin {
                let _ = stdin.write_all(format!("{script}\n").as_bytes());
            }
            let _ = Supervisor::global().wait(spawned.id, Duration::from_secs(10));
            Supervisor::global().stop(spawned.id, Duration::ZERO);
        }
    }

    /// Ends the shell, if one is open.
    pub(crate) fn close(&self) {
        if let Some(shell) = self.live.lock_ignoring_poison().take() {
            close(shell);
        }
    }

    fn label(&self) -> String {
        format!("{} ({})", self.transport.label(), self.name)
    }

    fn open(&self) -> io::Result<Live> {
        let mut command = self.transport.shell();
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let spawned = Supervisor::global().spawn(command, Kind::Tool, self.label())?;
        let (Some(stdin), Some(mut stdout)) = (spawned.stdin, spawned.stdout) else {
            Supervisor::global().stop(spawned.id, Duration::ZERO);
            return Err(io::Error::other("the shell has no pipes"));
        };
        let (sender, output) = channel();
        let reader = ide_core::thread::detach("copy channel", move || {
            let mut buffer = vec![0u8; CHUNK];
            while let Ok(read @ 1..) = io::Read::read(&mut stdout, &mut buffer) {
                if sender.send(buffer[..read].to_vec()).is_err() {
                    return;
                }
            }
        });
        if let Err(unstarted) = reader {
            Supervisor::global().stop(spawned.id, Duration::ZERO);
            return Err(unstarted.error);
        }
        let token = ide_remote::askpass::token();
        let mut shell = Live {
            id: spawned.id,
            stdin,
            output,
            pending: Vec::new(),
            token,
        };
        let started = shell.stdin.write_all(init(&shell.token).as_bytes());
        let ready = started.and_then(|()| {
            let marker = format!("{} ready", shell.token);
            read_line(&mut shell, &Ends::at(Instant::now() + OPEN_LIMIT), |line| {
                line == marker
            })
            .map(drop)
        });
        match ready {
            Ok(()) => Ok(shell),
            Err(error) => {
                close(shell);
                Err(error)
            }
        }
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.close();
    }
}

fn close(shell: Live) {
    drop(shell.stdin);
    Supervisor::global().stop(shell.id, Duration::from_millis(200));
}

/// What a new shell runs first: a folder of its own for the jobs' files, removed when it ends, the decoder and the way
/// to a process group that this machine has, and the function `r` that runs a job.
fn init(token: &str) -> String {
    format!(
        "D=$(mktemp -d 2>/dev/null||mktemp -d -t copy);export D;trap 'rm -rf \"$D\"' EXIT\n\
         if printf YQ==|base64 -d >/dev/null 2>&1;then B='base64 -d';else B='base64 -D';fi\n\
         if command -v setsid >/dev/null 2>&1;then G=s;elif command -v perl >/dev/null 2>&1;then G=p;else G=n;fi\n\
         r(){{ case $G in\n\
         s) setsid /bin/sh \"$D/s\" >\"$D/o\" 2>\"$D/e\" </dev/null & ;;\n\
         p) perl -e 'setpgrp(0,0);exec @ARGV' /bin/sh \"$D/s\" >\"$D/o\" 2>\"$D/e\" </dev/null & ;;\n\
         *) /bin/sh \"$D/s\" >\"$D/o\" 2>\"$D/e\" </dev/null & ;;\n\
         esac;P=$!;printf '%s pid %s %s\\n' {token} \"$P\" \"$G\";wait \"$P\";C=$?;\
         printf '%s end %s %s %s\\n' {token} \"$C\" $(($(wc -c <\"$D/o\"))) $(($(wc -c <\"$D/e\")));\
         cat \"$D/o\" \"$D/e\";rm -f \"$D/s\" \"$D/i\" \"$D/o\" \"$D/e\"; }}\n\
         printf '%s ready\\n' {token}\n"
    )
}

/// `bytes` as a here-document that `$B` decodes into `file` there.
fn here_document(file: &str, bytes: &[u8], token: &str) -> String {
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    let mut text = format!("$B >\"$D/{file}\" <<'{token}_{file}'\n");
    for line in encoded.as_bytes().chunks(LINE) {
        text.push_str(std::str::from_utf8(line).unwrap_or_default());
        text.push('\n');
    }
    text.push_str(&format!("{token}_{file}\n"));
    text
}

/// When waiting for a job's output stops: at its deadline, or once it is cancelled.
struct Ends<'a> {
    deadline: Instant,
    cancel: Option<&'a Cancel>,
}

impl Ends<'_> {
    fn at(deadline: Instant) -> Ends<'static> {
        Ends { deadline, cancel: None }
    }
}

/// How often a job that can be cancelled looks whether it was.
const CANCEL_LOOK: Duration = Duration::from_millis(50);

fn run_on(
    shell: &mut Live,
    script: &str,
    input: Option<&[u8]>,
    ends: &Ends<'_>,
    running: &AtomicU32,
) -> io::Result<Output> {
    let mut command = here_document("s", script.as_bytes(), &shell.token);
    if let Some(input) = input {
        command.push_str(&here_document("i", input, &shell.token));
    }
    command.push_str("r\n");
    shell.stdin.write_all(command.as_bytes())?;
    shell.stdin.flush()?;
    let started = format!("{} pid ", shell.token);
    let line = read_line(shell, ends, |line| line.starts_with(&started))?;
    let mut fields = line[started.len()..].split(' ');
    let pid = fields.next().and_then(|pid| pid.parse::<u32>().ok()).unwrap_or(0);
    let group = matches!(fields.next(), Some("s" | "p"));
    running.store(if group { pid | GROUP } else { pid }, Ordering::SeqCst);
    let ended = format!("{} end ", shell.token);
    let line = read_line(shell, ends, |line| line.starts_with(&ended))?;
    let numbers: Vec<i64> = line[ended.len()..]
        .split(' ')
        .filter_map(|field| field.parse().ok())
        .collect();
    let [code, out, err] = numbers[..] else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("a broken frame: {line}"),
        ));
    };
    let (out, err) = (
        usize::try_from(out).map_err(io::Error::other)?,
        usize::try_from(err).map_err(io::Error::other)?,
    );
    let mut body = read_exact(shell, out + err, ends)?;
    let stderr = body.split_off(out);
    Ok(Output {
        code: i32::try_from(code).unwrap_or(-1),
        stdout: body,
        stderr,
    })
}

/// Waits for more output until the deadline or the cancel of `ends`.
fn more(shell: &mut Live, ends: &Ends<'_>) -> io::Result<()> {
    loop {
        if ends.cancel.is_some_and(Cancel::is_cancelled) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "the job was cancelled"));
        }
        let left = ends.deadline.saturating_duration_since(Instant::now());
        let wait = if ends.cancel.is_some() {
            left.min(CANCEL_LOOK)
        } else {
            left
        };
        match shell.output.recv_timeout(wait) {
            Ok(bytes) => {
                shell.pending.extend_from_slice(&bytes);
                return Ok(());
            }
            Err(RecvTimeoutError::Timeout) if wait < left => {}
            Err(error) => return gone(error),
        }
    }
}

fn gone(error: RecvTimeoutError) -> io::Result<()> {
    match error {
        RecvTimeoutError::Timeout => Err(io::Error::new(io::ErrorKind::TimedOut, "the job passed its deadline")),
        RecvTimeoutError::Disconnected => Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the shell there ended")),
    }
}

/// The first whole line that `wanted` takes, dropping the lines before it.
fn read_line(shell: &mut Live, ends: &Ends<'_>, wanted: impl Fn(&str) -> bool) -> io::Result<String> {
    loop {
        while let Some(end) = shell.pending.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = shell.pending.drain(..=end).collect();
            let text = String::from_utf8_lossy(&line[..end]).into_owned();
            if wanted(&text) {
                return Ok(text);
            }
        }
        more(shell, ends)?;
    }
}

fn read_exact(shell: &mut Live, length: usize, ends: &Ends<'_>) -> io::Result<Vec<u8>> {
    while shell.pending.len() < length {
        more(shell, ends)?;
    }
    let rest = shell.pending.split_off(length);
    Ok(std::mem::replace(&mut shell.pending, rest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Local;

    fn pair() -> (Channel, Channel) {
        let transport: Arc<dyn Transport> = Arc::new(Local::new(std::path::Path::new("/tmp")));
        (
            Channel::new("short", transport.clone()),
            Channel::new("long", transport),
        )
    }

    #[test]
    fn jobs_run_one_after_the_other_on_one_shell_with_binary_output() {
        let (short, long) = pair();
        let first = short
            .run(
                "printf 'a\\000b'; echo oops >&2; exit 3",
                None,
                Duration::from_secs(10),
                &long,
            )
            .unwrap();
        assert_eq!(first.code, 3);
        assert_eq!(first.stdout, b"a\0b");
        assert_eq!(first.stderr, b"oops\n");
        let input: Vec<u8> = (0..=255u8).cycle().take(200_000).collect();
        let second = short
            .run("cat \"$D/i\"", Some(&input), Duration::from_secs(10), &long)
            .unwrap();
        assert_eq!(second.stdout, input, "content inside the command arrives whole");
        let pid = |c: &Channel| c.live.lock_ignoring_poison().as_ref().map(|live| live.id);
        let before = pid(&short);
        short.run("true", None, Duration::from_secs(10), &long).unwrap();
        assert_eq!(pid(&short), before, "the shell stays open");
    }

    #[test]
    fn a_job_past_its_deadline_ends_there_and_its_channel_opens_anew() {
        let (short, long) = pair();
        let dir = ide_core::testing::scratch("copy-channel-deadline");
        let (mark, pid) = (dir.join("still-running"), dir.join("pid"));
        let quoted = |path: &std::path::Path| crate::scripts::quote(&path.to_string_lossy());
        let script = format!("sleep 30 & echo $! >{}; wait $!; touch {}", quoted(&pid), quoted(&mark));
        let started = Instant::now();
        let error = long.run(&script, None, Duration::from_millis(500), &short).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(15));
        assert!(long.live.lock_ignoring_poison().is_none(), "the channel closed");
        let again = long.run("echo again", None, Duration::from_secs(10), &short).unwrap();
        assert_eq!(again.stdout, b"again\n");
        let pid = std::fs::read_to_string(&pid).unwrap();
        ide_core::testing::eventually(Duration::from_secs(10), "the job ended there", || {
            !std::process::Command::new("/bin/kill")
                .args(["-0", pid.trim()])
                .status()
                .unwrap()
                .success()
        });
        assert!(!mark.exists());
    }
}
