//! The program's PTY: started as the leader of a new session with the terminal as its controlling one, and its end
//! watched through the poller: a kqueue process filter on macOS, a pidfd on Linux.

use std::collections::HashMap;
use std::ffi::CString;
use std::fs::File;
use std::io;
#[cfg(target_vendor = "apple")]
use std::num::NonZeroI32;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::ExitStatus;
use std::sync::Arc;

#[cfg(target_vendor = "apple")]
use polling::os::kqueue::{PollerKqueueExt, Process, ProcessOps};
use polling::{Event, PollMode, Poller};

/// What to start in the PTY.
#[derive(Debug, Clone)]
pub(crate) struct Launch {
    pub(crate) program: PathBuf,
    pub(crate) args: Vec<String>,
    pub(crate) cwd: PathBuf,
    /// Set on top of the app's own environment.
    pub(crate) env: HashMap<String, String>,
}

/// A program in a PTY. Dropping it hangs up and waits for the program.
pub(crate) struct Pty {
    child: Child,
    file: File,
    /// The terminal's side, held until its output is read: macOS drops what the master has not read once the last
    /// descriptor of that side closes, as when the program ends.
    slave: Option<OwnedFd>,
    /// The program's pidfd, which the poller hears its end through; `None` where the kernel gave none.
    #[cfg(target_os = "linux")]
    exit: Option<OwnedFd>,
}

/// The program, which only its `Pty` waits for.
struct Child {
    pid: libc::pid_t,
    status: Option<ExitStatus>,
}

/// The signals the program starts with at their default, whatever the app does with them.
const DEFAULT_SIGNALS: [libc::c_int; 7] = [
    libc::SIGCHLD,
    libc::SIGHUP,
    libc::SIGINT,
    libc::SIGQUIT,
    libc::SIGTERM,
    libc::SIGALRM,
    libc::SIGPIPE,
];

/// Starts `launch` in a new PTY of `size`.
pub(crate) fn spawn(launch: &Launch, size: &libc::winsize) -> io::Result<Pty> {
    let (master, slave) = open(size)?;
    let pid = start(launch, &slave).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("could not start {}: {error}", launch.program.display()),
        )
    })?;
    let pty = Pty {
        child: Child { pid, status: None },
        file: File::from(master),
        slave: Some(slave),
        #[cfg(target_os = "linux")]
        exit: ide_core::system::pidfd(pid).ok(),
    };
    set_nonblocking(pty.file.as_raw_fd())?;
    Ok(pty)
}

/// Starts the program on the terminal side `slave`, leading a new session whose controlling terminal it is. macOS
/// gives a session its controlling terminal only through `TIOCSCTTY` in the program's own process, which
/// `posix_spawn` cannot ask for, and without one ⌃C, ⌃Z and job control reach nothing; so this forks.
fn start(launch: &Launch, slave: &OwnedFd) -> io::Result<libc::pid_t> {
    let inherited = open_descriptors();
    let mut command = std::process::Command::new(&launch.program);
    command
        .args(&launch.args)
        .envs(&launch.env)
        .stdin(slave.try_clone()?)
        .stdout(slave.try_clone()?)
        .stderr(slave.try_clone()?);
    // A folder that went away leaves the program in the app's instead of failing the start, as `chdir` here allows.
    let cwd = CString::new(launch.cwd.as_os_str().as_bytes()).ok();
    // SAFETY: The closure runs between fork and exec and calls only async-signal-safe functions on values made
    // before the fork.
    unsafe {
        command.pre_exec(move || {
            if libc::setsid() == -1 || libc::ioctl(0, libc::TIOCSCTTY.into(), 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            if let Some(cwd) = &cwd {
                libc::chdir(cwd.as_ptr());
            }
            for signal in DEFAULT_SIGNALS {
                libc::signal(signal, libc::SIG_DFL);
            }
            let mut none: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&raw mut none);
            libc::sigprocmask(libc::SIG_SETMASK, &raw const none, std::ptr::null_mut());
            for &fd in &inherited {
                if fd > 2 && libc::fcntl(fd, libc::F_GETFD) & libc::FD_CLOEXEC == 0 {
                    libc::close(fd);
                }
            }
            Ok(())
        });
    }
    let child = command.spawn()?;
    libc::pid_t::try_from(child.id()).map_err(|_| io::Error::other("a pid beyond pid_t"))
}

/// The descriptors this process has open; libraries that open files without close-on-exec would hand theirs to the
/// program.
#[cfg(target_os = "linux")]
fn open_descriptors() -> Vec<RawFd> {
    std::fs::read_dir("/proc/self/fd")
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .collect()
}

/// The descriptors this process has open; libraries that open files without close-on-exec would hand theirs to the
/// program.
#[cfg(target_vendor = "apple")]
fn open_descriptors() -> Vec<RawFd> {
    let size = std::mem::size_of::<libc::proc_fdinfo>();
    // SAFETY: getpid has no preconditions; with a null buffer proc_pidinfo only says how many bytes the list takes.
    let (pid, bytes) = unsafe {
        let pid = libc::getpid();
        (
            pid,
            libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0),
        )
    };
    let Ok(bytes) = usize::try_from(bytes) else {
        return Vec::new();
    };
    let mut list: Vec<libc::proc_fdinfo> = Vec::with_capacity(bytes / size + 16);
    let room = libc::c_int::try_from(list.capacity() * size).unwrap_or(libc::c_int::MAX);
    // SAFETY: proc_pidinfo writes whole records, at most `room` bytes, into the vector's spare capacity.
    let written = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, list.as_mut_ptr().cast(), room) };
    let count = usize::try_from(written).unwrap_or(0) / size;
    // SAFETY: proc_pidinfo initialized the first `count` records, which fit the capacity it was given.
    unsafe { list.set_len(count.min(list.capacity())) };
    list.iter().map(|info| info.proc_fd).collect()
}

impl Child {
    /// How the program ended, reaping it, without waiting unless `wait`; an error where it was reaped elsewhere.
    fn reap(&mut self, wait: bool) -> io::Result<Option<ExitStatus>> {
        if self.status.is_some() {
            return Ok(self.status);
        }
        let mut status: libc::c_int = 0;
        let options = if wait { 0 } else { libc::WNOHANG };
        loop {
            // SAFETY: waitpid writes one c_int to the live local; `pid` is a child of this process that only this
            // `Child` reaps.
            let result = unsafe { libc::waitpid(self.pid, &raw mut status, options) };
            if result == self.pid {
                self.status = Some(ExitStatus::from_raw(status));
                return Ok(self.status);
            }
            if result == 0 {
                return Ok(None);
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }
}

/// A new PTY pair, both ends closed on exec, with UTF-8 input so the line editor erases whole characters.
fn open(size: &libc::winsize) -> io::Result<(OwnedFd, OwnedFd)> {
    let (mut master, mut slave): (RawFd, RawFd) = (-1, -1);
    let mut size = *size;
    // SAFETY: openpty writes two descriptors into live values and reads one winsize; name and termios may be null.
    let status = unsafe {
        libc::openpty(
            &raw mut master,
            &raw mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &raw mut size,
        )
    };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openpty succeeded, so both descriptors are open and owned by nothing else.
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    for fd in [master.as_raw_fd(), slave.as_raw_fd()] {
        // SAFETY: fcntl changes the flags of a descriptor that `master` or `slave` keeps open.
        if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } == -1 {
            return Err(io::Error::last_os_error());
        }
    }
    // SAFETY: An all-zero termios is a valid value for tcgetattr to overwrite.
    let mut settings: libc::termios = unsafe { std::mem::zeroed() };
    // SAFETY: tcgetattr and tcsetattr read and write one live termios for a descriptor `master` keeps open.
    unsafe {
        if libc::tcgetattr(master.as_raw_fd(), &raw mut settings) == 0 {
            settings.c_iflag |= libc::IUTF8;
            libc::tcsetattr(master.as_raw_fd(), libc::TCSANOW, &raw const settings);
        }
    }
    Ok((master, slave))
}

pub(crate) fn set_nonblocking(fd: RawFd) -> io::Result<()> {
    // SAFETY: fcntl reads and changes the status flags of a descriptor the caller keeps open.
    let status = unsafe { libc::fcntl(fd, libc::F_SETFL, libc::fcntl(fd, libc::F_GETFL, 0) | libc::O_NONBLOCK) };
    if status == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

impl Pty {
    /// The master side, which reads the program's output and takes its input.
    pub(crate) fn file(&self) -> &File {
        &self.file
    }

    /// Closes the held terminal's side once its output is read, so the master sees the end where nothing else holds
    /// it; whether it held it.
    pub(crate) fn release(&mut self) -> bool {
        self.slave.take().is_some()
    }

    /// Whether it still holds the terminal's side.
    pub(crate) fn holds_slave(&self) -> bool {
        self.slave.is_some()
    }

    /// The program's process number.
    pub(crate) fn pid(&self) -> u32 {
        self.child.pid.unsigned_abs()
    }

    /// Adds the master side with `interest` and the program's end under `exit_key` to `poller`; `Ok(false)` when the
    /// program's end cannot be watched.
    #[cfg(target_os = "linux")]
    pub(crate) fn register(&self, poller: &Arc<Poller>, interest: Event, exit_key: usize) -> io::Result<bool> {
        // SAFETY: the reader thread owns both the PTY and the poller and calls `deregister` before either is dropped.
        unsafe { poller.add_with_mode(&self.file, interest, PollMode::Level)? };
        let Some(exit) = &self.exit else {
            return Ok(false);
        };
        // SAFETY: `self` owns the pidfd and, as above, outlives its registration.
        unsafe { poller.add_with_mode(exit, Event::readable(exit_key), PollMode::Oneshot)? };
        Ok(true)
    }

    /// Adds the master side with `interest` and the program's end under `exit_key` to `poller`; `Ok(false)` when the
    /// program ended before it could be watched.
    #[cfg(target_vendor = "apple")]
    pub(crate) fn register(&self, poller: &Arc<Poller>, interest: Event, exit_key: usize) -> io::Result<bool> {
        // SAFETY: the reader thread owns both the PTY and the poller and calls `deregister` before either is dropped.
        unsafe { poller.add_with_mode(&self.file, interest, PollMode::Level)? };
        let Some(pid) = NonZeroI32::new(self.child.pid) else {
            return Ok(false);
        };
        // SAFETY: the child is reaped only by `self`, which outlives the registration as above.
        let exit = unsafe { Process::from_pid(pid, ProcessOps::Exit) };
        match poller.add_filter(exit, exit_key, PollMode::Oneshot) {
            Ok(()) => Ok(true),
            Err(error) if error.raw_os_error() == Some(libc::ESRCH) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Changes what the master side is watched for.
    pub(crate) fn reregister(&self, poller: &Arc<Poller>, interest: Event) -> io::Result<()> {
        poller.modify_with_mode(&self.file, interest, PollMode::Level)
    }

    /// Takes the PTY and the program's end out of `poller`.
    #[cfg(target_os = "linux")]
    pub(crate) fn deregister(&self, poller: &Arc<Poller>) {
        let _ = poller.delete(&self.file);
        if let Some(exit) = &self.exit {
            let _ = poller.delete(exit);
        }
    }

    /// Takes the PTY and the program's end out of `poller`.
    #[cfg(target_vendor = "apple")]
    pub(crate) fn deregister(&self, poller: &Arc<Poller>) {
        let _ = poller.delete(&self.file);
        let Some(pid) = NonZeroI32::new(self.child.pid) else {
            return;
        };
        // SAFETY: as in `register`; deleting a filter the kernel already dropped after the exit only fails.
        let exit = unsafe { Process::from_pid(pid, ProcessOps::Exit) };
        let _ = poller.delete_filter(exit);
    }

    /// How the program ended, once it has.
    pub(crate) fn exit_status(&mut self) -> Option<ExitStatus> {
        self.child.reap(false).ok().flatten()
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        if let Ok(None) = self.child.reap(false)
            && self.child.pid > 0
        {
            // SAFETY: kill only sends a signal to the program, a child of this process that has not been waited for.
            unsafe {
                libc::kill(self.child.pid, libc::SIGHUP);
            }
        }
        let _ = self.child.reap(true);
    }
}

#[cfg(test)]
#[path = "pty_tests.rs"]
mod tests;
