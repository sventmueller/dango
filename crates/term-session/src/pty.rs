//! The program's PTY: started as the leader of a new session with the terminal as its controlling one, and its end
//! watched through the poller.

use std::collections::HashMap;
use std::ffi::{CStr, CString, OsStr};
use std::fs::File;
use std::io;
use std::num::NonZeroI32;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::sync::Arc;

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
}

/// The program, which only its `Pty` waits for.
struct Child {
    pid: libc::pid_t,
    status: Option<ExitStatus>,
}

/// `POSIX_SPAWN_SETSID` from `<spawn.h>`, which the libc crate lacks.
const POSIX_SPAWN_SETSID: libc::c_int = 0x0400;
/// `TIOCPTYGNAME` from `<sys/ttycom.h>`, which writes the terminal side's path into 128 bytes.
const TIOCPTYGNAME: libc::c_ulong = 0x4080_7453;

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
    let terminal = terminal_path(&master)?;
    let pid = start(launch, &terminal).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("could not start {}: {error}", launch.program.display()),
        )
    })?;
    let pty = Pty {
        child: Child { pid, status: None },
        file: File::from(master),
        slave: Some(slave),
    };
    set_nonblocking(pty.file.as_raw_fd())?;
    Ok(pty)
}

/// The path of the terminal side of the PTY whose master is `master`.
fn terminal_path(master: &OwnedFd) -> io::Result<CString> {
    let mut name = [0u8; 128];
    // SAFETY: TIOCPTYGNAME writes at most 128 bytes, a NUL-terminated path, into the live buffer.
    if unsafe { libc::ioctl(master.as_raw_fd(), TIOCPTYGNAME, name.as_mut_ptr()) } == -1 {
        return Err(io::Error::last_os_error());
    }
    CStr::from_bytes_until_nul(&name)
        .map(CStr::to_owned)
        .map_err(|_| io::Error::other("the terminal's path has no end"))
}

/// Starts the program with `posix_spawn`, which unlike `fork` copies nothing of the app's memory map on the calling
/// thread; in the new session, opening `terminal` makes it the controlling terminal.
fn start(launch: &Launch, terminal: &CStr) -> io::Result<libc::pid_t> {
    let env = environment(&launch.env)?;
    let path = env
        .iter()
        .find_map(|entry| entry.to_bytes().strip_prefix(b"PATH="))
        .map(OsStr::from_bytes);
    let program = c_string(resolve(&launch.program, path).as_os_str().as_bytes())?;
    let mut argv = vec![c_string(launch.program.as_os_str().as_bytes())?];
    for arg in &launch.args {
        argv.push(c_string(arg.as_bytes())?);
    }
    let cwd = CString::new(launch.cwd.as_os_str().as_bytes()).ok();
    let attributes = Attributes::new()?;
    // A folder that went away leaves the program in the app's instead of failing the start.
    let in_folder = |program: &CStr, argv: &[CString]| {
        let attempt = |cwd| spawn_with(program, argv, &env, &attributes, &actions(terminal, cwd)?);
        match cwd.as_deref() {
            Some(cwd) => attempt(Some(cwd)).or_else(|_| attempt(None)),
            None => attempt(None),
        }
    };
    match in_folder(&program, &argv) {
        Err(error) if error.raw_os_error() == Some(libc::ENOEXEC) => {
            // As execvp does, a file without an interpreter line runs in sh.
            let mut script = vec![c"sh".to_owned(), program];
            script.extend(argv.into_iter().skip(1));
            in_folder(c"/bin/sh", &script)
        }
        started => started,
    }
}

fn c_string(bytes: &[u8]) -> io::Result<CString> {
    CString::new(bytes).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a NUL byte in the program's start"))
}

/// The app's environment with `extra` set on top, as `NAME=value`.
fn environment(extra: &HashMap<String, String>) -> io::Result<Vec<CString>> {
    let mut entries = Vec::new();
    for (name, value) in std::env::vars_os() {
        if name.to_str().is_none_or(|name| !extra.contains_key(name)) {
            entries.push(c_string(&[name.as_bytes(), b"=", value.as_bytes()].concat())?);
        }
    }
    for (name, value) in extra {
        entries.push(c_string(format!("{name}={value}").as_bytes())?);
    }
    Ok(entries)
}

/// Where `program` is: as it is with a slash in it, else the first executable file of that name on `path`, the
/// program's own PATH, as execvp looks.
fn resolve(program: &Path, path: Option<&OsStr>) -> PathBuf {
    if program.as_os_str().as_bytes().contains(&b'/') {
        return program.to_path_buf();
    }
    let path = path.unwrap_or(OsStr::new("/usr/bin:/bin"));
    path.as_bytes()
        .split(|byte| *byte == b':')
        .map(|dir| {
            if dir.is_empty() {
                Path::new(".")
            } else {
                Path::new(OsStr::from_bytes(dir))
            }
        })
        .map(|dir| dir.join(program))
        .find(|candidate| {
            let executable = CString::new(candidate.as_os_str().as_bytes())
                // SAFETY: access only reads the NUL-terminated path.
                .is_ok_and(|path| unsafe { libc::access(path.as_ptr(), libc::X_OK) } == 0);
            executable && candidate.is_file()
        })
        .unwrap_or_else(|| program.to_path_buf())
}

/// The file actions: into `cwd` where given, then the terminal opened as standard input, output and error.
fn actions(terminal: &CStr, cwd: Option<&CStr>) -> io::Result<Actions> {
    let mut actions = Actions::new()?;
    let raw = &raw mut actions.0;
    // SAFETY: Each call adds an action to the initialized list `actions` owns and copies the strings it is given.
    unsafe {
        if let Some(cwd) = cwd {
            check(libc::posix_spawn_file_actions_addchdir_np(raw, cwd.as_ptr()))?;
        }
        check(libc::posix_spawn_file_actions_addopen(
            raw,
            0,
            terminal.as_ptr(),
            libc::O_RDWR,
            0,
        ))?;
        check(libc::posix_spawn_file_actions_adddup2(raw, 0, 1))?;
        check(libc::posix_spawn_file_actions_adddup2(raw, 0, 2))?;
    }
    Ok(actions)
}

fn spawn_with(
    program: &CStr,
    argv: &[CString],
    env: &[CString],
    attributes: &Attributes,
    actions: &Actions,
) -> io::Result<libc::pid_t> {
    let pointers = |strings: &[CString]| -> Vec<*mut libc::c_char> {
        strings
            .iter()
            .map(|string| string.as_ptr().cast_mut())
            .chain([std::ptr::null_mut()])
            .collect()
    };
    let (argv, envp) = (pointers(argv), pointers(env));
    let mut pid: libc::pid_t = 0;
    // SAFETY: The path, both NULL-terminated lists and their strings, the file actions and the attributes live
    // through the call, which only reads them and writes the pid.
    check(unsafe {
        libc::posix_spawn(
            &raw mut pid,
            program.as_ptr(),
            &raw const actions.0,
            &raw const attributes.0,
            argv.as_ptr(),
            envp.as_ptr(),
        )
    })?;
    Ok(pid)
}

/// A `posix_spawn` result as a `Result`: the functions return the error instead of setting errno.
fn check(status: libc::c_int) -> io::Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status))
    }
}

/// Spawn attributes: a new session, the signals of `DEFAULT_SIGNALS` at their default, none blocked, and only the
/// descriptors the file actions make.
struct Attributes(libc::posix_spawnattr_t);

impl Attributes {
    fn new() -> io::Result<Attributes> {
        let mut raw: libc::posix_spawnattr_t = std::ptr::null_mut();
        // SAFETY: init writes a new attribute object into the live local.
        check(unsafe { libc::posix_spawnattr_init(&raw mut raw) })?;
        let mut attributes = Attributes(raw);
        let flags = POSIX_SPAWN_SETSID
            | libc::POSIX_SPAWN_SETSIGDEF
            | libc::POSIX_SPAWN_SETSIGMASK
            | libc::POSIX_SPAWN_CLOEXEC_DEFAULT;
        // SAFETY: An all-zero sigset_t is a valid value for sigemptyset to overwrite.
        let (mut defaults, mut none): (libc::sigset_t, libc::sigset_t) = unsafe { std::mem::zeroed() };
        // SAFETY: The calls fill two live signal sets and copy them and the flags into the attributes `attributes`
        // owns.
        unsafe {
            libc::sigemptyset(&raw mut defaults);
            libc::sigemptyset(&raw mut none);
            for signal in DEFAULT_SIGNALS {
                libc::sigaddset(&raw mut defaults, signal);
            }
            let raw = &raw mut attributes.0;
            check(libc::posix_spawnattr_setsigdefault(raw, &raw const defaults))?;
            check(libc::posix_spawnattr_setsigmask(raw, &raw const none))?;
            check(libc::posix_spawnattr_setflags(
                raw,
                libc::c_short::try_from(flags).unwrap_or_default(),
            ))?;
        }
        Ok(attributes)
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: Destroys the attributes `new` initialized, once.
        unsafe { libc::posix_spawnattr_destroy(&raw mut self.0) };
    }
}

/// A list of spawn file actions.
struct Actions(libc::posix_spawn_file_actions_t);

impl Actions {
    fn new() -> io::Result<Actions> {
        let mut raw: libc::posix_spawn_file_actions_t = std::ptr::null_mut();
        // SAFETY: init writes a new, empty list into the live local.
        check(unsafe { libc::posix_spawn_file_actions_init(&raw mut raw) })?;
        Ok(Actions(raw))
    }
}

impl Drop for Actions {
    fn drop(&mut self) {
        // SAFETY: Destroys the list `new` initialized, once.
        unsafe { libc::posix_spawn_file_actions_destroy(&raw mut self.0) };
    }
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
    /// program ended before it could be watched.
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
