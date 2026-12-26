//! What the crates' tests and the app's self-tests share, behind the feature `testing`: a folder of its own for each
//! test that goes away with it, files, executable scripts and git repositories in it, a writer that fails, a wait for a
//! condition or an event, a thread's CPU time for timing budgets, numbers that look random, and a test's own clock and
//! order of work (E354).
#![expect(clippy::panic, reason = "test support: a failure is the test's report")]

mod deterministic;
mod dice;

pub use dice::Dice;

pub use deterministic::{Deterministic, ITERATIONS_VARIABLE, ManualClock, RunQueue, SEED_VARIABLE, deterministic};

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use crate::sync::LockIgnoringPoison;

/// An empty folder of its own for one test, removed when it is dropped. Its path has no symbolic links, so it
/// compares equal to what the system reports for files in it (`/private/var` for `/var`).
#[derive(Debug)]
pub struct Scratch(PathBuf);

impl Scratch {
    /// A new empty folder whose name starts with `name`; no other test of this process gets the same one.
    pub fn new(name: &str) -> Scratch {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ide-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        Scratch(dir.canonicalize().unwrap_or(dir))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// The folder's path, leaving the folder in place, for what must outlive the test's own scope.
    pub fn keep(self) -> PathBuf {
        std::mem::ManuallyDrop::new(self).0.clone()
    }
}

/// A new empty folder for one test; see [`Scratch`].
pub fn scratch(name: &str) -> Scratch {
    Scratch::new(name)
}

impl std::ops::Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for Scratch {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<std::ffi::OsStr> for Scratch {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.0.as_os_str()
    }
}

impl PartialEq<Scratch> for Path {
    fn eq(&self, scratch: &Scratch) -> bool {
        self == scratch.0
    }
}

impl PartialEq<Scratch> for &Path {
    fn eq(&self, scratch: &Scratch) -> bool {
        *self == scratch.0
    }
}

impl PartialEq<Scratch> for PathBuf {
    fn eq(&self, scratch: &Scratch) -> bool {
        *self == scratch.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Writes `content` to the file `path`, creating the folders on the way.
#[track_caller]
pub fn write(path: impl AsRef<Path>, content: impl AsRef<[u8]>) {
    let path = path.as_ref();
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(path, content));
    written.unwrap_or_else(|e| panic!("{}: {e}", path.display()));
}

/// Writes `text` to the executable file `path`, creating the folders on the way.
#[track_caller]
pub fn executable(path: impl AsRef<Path>, text: impl AsRef<[u8]>) {
    let path = path.as_ref();
    write(path, text);
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
}

/// Writes `body` as the executable script `name` in `dir`; its path.
#[track_caller]
pub fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    executable(&path, body);
    path
}

/// Runs `git args` in `dir`, apart from the user's configuration and with a name and address for commits; what it
/// printed, without the line's end.
#[track_caller]
pub fn git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("/usr/bin/git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.org"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap_or_else(|e| panic!("git {args:?} in {}: {e}", dir.display()));
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim_end().to_string()
}

/// A writer that takes a number of bytes and then fails every write, as a full disk or a pipe whose reader died does.
/// Its clones share what it took.
#[derive(Debug, Clone)]
pub struct FailingWriter {
    limit: usize,
    kind: io::ErrorKind,
    taken: Arc<Mutex<Vec<u8>>>,
}

impl FailingWriter {
    /// A writer that takes `limit` bytes and fails with `kind` once they are taken.
    pub fn after(limit: usize, kind: io::ErrorKind) -> FailingWriter {
        FailingWriter {
            limit,
            kind,
            taken: Arc::default(),
        }
    }

    /// What the writer and its clones took.
    pub fn taken(&self) -> Vec<u8> {
        self.taken.lock_ignoring_poison().clone()
    }
}

impl io::Write for FailingWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut taken = self.taken.lock_ignoring_poison();
        let room = self.limit.saturating_sub(taken.len());
        if room == 0 && !buf.is_empty() {
            return Err(io::Error::from(self.kind));
        }
        let n = buf.len().min(room);
        taken.extend_from_slice(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Makes a named pipe at `path`, as a hostile folder may hold one where a file is expected.
pub fn named_pipe(path: &Path) {
    let made = std::process::Command::new("/usr/bin/mkfifo").arg(path).status();
    assert!(made.is_ok_and(|status| status.success()), "mkfifo {}", path.display());
}

/// Polls `condition` until it holds, panicking with `what` once `limit` passed without it. Where the code under test
/// takes its time and its threads from outside, [`Deterministic`] reaches the state in order instead.
#[track_caller]
pub fn eventually(limit: std::time::Duration, what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + limit;
    while !condition() {
        assert!(std::time::Instant::now() < deadline, "not within {limit:?}: {what}");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Polls `attempt` until it gives a value, panicking with what its last refusal said once `limit` passed without one.
#[track_caller]
pub fn eventually_ok<T, E: std::fmt::Display>(
    limit: std::time::Duration,
    mut attempt: impl FnMut() -> Result<T, E>,
) -> T {
    let deadline = std::time::Instant::now() + limit;
    loop {
        match attempt() {
            Ok(value) => return value,
            Err(why) => assert!(std::time::Instant::now() < deadline, "not within {limit:?}: {why}"),
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Receives from `events` until `pick` takes an event, dropping the ones it passes over; panics with `what` once `limit`
/// passed or every sender is gone without one.
#[track_caller]
pub fn receive_until<T, U>(
    events: &std::sync::mpsc::Receiver<T>,
    limit: std::time::Duration,
    what: &str,
    mut pick: impl FnMut(T) -> Option<U>,
) -> U {
    let deadline = std::time::Instant::now() + limit;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match events.recv_timeout(left) {
            Ok(event) => {
                if let Some(picked) = pick(event) {
                    return picked;
                }
            }
            Err(why) => panic!("not within {limit:?}: {what} ({why})"),
        }
    }
}

/// Waits until a server on this Mac's `port` greets a new connection with `greeting`, as sshd does once it is up; a
/// port Docker publishes takes connections before the container's server does.
#[track_caller]
pub fn greeted(port: u16, greeting: &[u8], limit: std::time::Duration) {
    use std::io::Read;
    eventually_ok(limit, || {
        let mut stream = std::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))?;
        stream.set_read_timeout(Some(std::time::Duration::from_secs(1)))?;
        let mut said = vec![0; greeting.len()];
        stream.read_exact(&mut said)?;
        if said == greeting {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "port {port} said {:?}",
                String::from_utf8_lossy(&said)
            )))
        }
    });
}

/// The CPU time of the calling thread, so other processes competing for the cores do not count against a budget.
pub fn thread_time() -> std::time::Duration {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
    std::time::Duration::new(
        u64::try_from(now.tv_sec).unwrap_or(0),
        u32::try_from(now.tv_nsec).unwrap_or(0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_folder_is_its_own_and_goes_away_with_it() {
        let one = scratch("testing");
        let two = scratch("testing");
        assert_ne!(one.path(), two.path());
        std::fs::write(one.join("file"), "x").unwrap();
        let kept = one.to_path_buf();
        drop(one);
        assert!(!kept.exists());
        assert!(two.is_dir());
    }

    #[test]
    fn a_failing_writer_takes_its_bytes_and_then_refuses() {
        use std::io::Write;
        let mut writer = FailingWriter::after(3, io::ErrorKind::StorageFull);
        let seen = writer.clone();
        let error = writer.write_all(b"abcd").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::StorageFull);
        assert_eq!(seen.taken(), b"abc");
        assert_eq!(writer.write(b"").unwrap(), 0);
        assert!(writer.write(b"e").is_err());
    }

    #[test]
    fn eventually_returns_once_its_condition_holds() {
        let mut asked = 0;
        eventually(std::time::Duration::from_secs(30), "the third question", || {
            asked += 1;
            asked == 3
        });
        assert_eq!(asked, 3);
    }

    #[test]
    #[should_panic(expected = "never")]
    fn eventually_gives_up_at_its_limit() {
        eventually(std::time::Duration::from_millis(30), "never", || false);
    }

    #[test]
    fn eventually_ok_hands_out_the_first_value_and_reports_the_last_refusal() {
        let mut asked = 0;
        let value = eventually_ok(std::time::Duration::from_secs(30), || {
            asked += 1;
            if asked == 3 {
                Ok(asked * 10)
            } else {
                Err(format!("asked {asked}"))
            }
        });
        assert_eq!(value, 30);
        let refused = std::panic::catch_unwind(|| {
            eventually_ok::<(), &str>(std::time::Duration::from_millis(30), || Err("still not"));
        });
        let message = refused.unwrap_err().downcast::<String>().unwrap();
        assert!(message.contains("still not"), "{message}");
    }

    #[test]
    fn receive_until_passes_over_events_until_one_is_picked() {
        let (tx, rx) = std::sync::mpsc::channel();
        for n in 1..=4 {
            tx.send(n).unwrap();
        }
        let mut passed = Vec::new();
        let picked = receive_until(&rx, std::time::Duration::from_secs(30), "an even number above 2", |n| {
            passed.push(n);
            (n > 2 && n % 2 == 0).then_some(n * 10)
        });
        assert_eq!(picked, 40);
        assert_eq!(passed, [1, 2, 3, 4]);
        drop(tx);
        let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            receive_until(&rx, std::time::Duration::from_secs(30), "more", Some)
        }));
        let message = refused.unwrap_err().downcast::<String>().unwrap();
        assert!(message.contains("more"), "{message}");
    }

    #[test]
    fn a_server_is_greeted_once_it_says_its_greeting() {
        use std::io::Write;
        let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            for (n, stream) in listener.incoming().take(2).enumerate() {
                let said: &[u8] = if n == 0 { b"HTTP/1.1" } else { b"SSH-2.0-OpenSSH" };
                stream.unwrap().write_all(said).unwrap();
            }
        });
        greeted(port, b"SSH-", std::time::Duration::from_secs(30));
        server.join().unwrap();
    }

    #[test]
    fn a_file_is_written_with_its_folders_and_committed() {
        let dir = scratch("testing-git");
        write(dir.join("a/b.txt"), "one");
        git(&dir, &["init", "--quiet", "--initial-branch=main"]);
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "--quiet", "-m", "first"]);
        assert_eq!(git(&dir, &["show", "HEAD:a/b.txt"]), "one");
        assert_eq!(git(&dir, &["log", "--format=%an %s"]), "Test first");
    }

    #[test]
    fn a_script_runs() {
        let dir = scratch("testing-script");
        let path = script(&dir, "hello", "#!/bin/sh\necho hello\n");
        let output = std::process::Command::new(&path).output().unwrap();
        assert_eq!(output.stdout, b"hello\n");
    }

    #[test]
    fn the_thread_time_grows_with_work_on_the_thread() {
        let start = thread_time();
        let mut spun = 0_u64;
        while thread_time() == start {
            spun = std::hint::black_box(spun.wrapping_add(1));
        }
        assert!(thread_time() > start);
    }
}
