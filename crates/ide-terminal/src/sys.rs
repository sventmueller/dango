//! The calls into the C library: the foreground group, process arguments, signals, the PTY's window size and the host
//! name; what concerns any process is in `ide_core::system`.

use std::fs::File;
use std::io;
use std::os::fd::{AsFd, BorrowedFd};
#[cfg(target_vendor = "apple")]
use std::sync::OnceLock;

use rustix::event::{PollFd, PollFlags, Timespec};
use rustix::termios::{LocalModes, Termios, Winsize};

/// The foreground process group of the terminal whose master side is `master`.
pub(crate) fn foreground_group(master: &File) -> Option<i32> {
    let group = rustix::termios::tcgetpgrp(master).ok()?.as_raw_pid();
    (group > 0).then_some(group)
}

#[cfg(target_vendor = "apple")]
thread_local! {
    /// The room `arguments` has the system write into, kept for the thread's next call: a megabyte made and touched
    /// anew for each process would cost more than the call.
    static ARGUMENTS: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The arguments `pid` was started with, `None` when the system does not tell (a kernel thread, a zombie).
#[cfg(target_os = "linux")]
pub(crate) fn arguments(pid: i32) -> Option<Vec<String>> {
    split_arguments(&std::fs::read(format!("/proc/{pid}/cmdline")).ok()?)
}

/// The arguments in a `/proc/<pid>/cmdline`, each ended by a zero byte.
#[cfg(target_os = "linux")]
fn split_arguments(bytes: &[u8]) -> Option<Vec<String>> {
    let bytes = bytes.strip_suffix(&[0]).unwrap_or(bytes);
    (!bytes.is_empty()).then(|| {
        bytes
            .split(|&byte| byte == 0)
            .map(|argument| String::from_utf8_lossy(argument).into_owned())
            .collect()
    })
}

/// The arguments `pid` was started with, `None` when the system does not tell (another user's process, a zombie).
#[cfg(target_vendor = "apple")]
pub(crate) fn arguments(pid: i32) -> Option<Vec<String>> {
    let space = argument_space()?;
    ARGUMENTS.with(|buffer| {
        let mut buffer = buffer.try_borrow_mut().ok()?;
        if buffer.len() < space {
            buffer.resize(space, 0);
        }
        let size = sysctl(&mut [libc::CTL_KERN, libc::KERN_PROCARGS2, pid], &mut buffer[..space])?;
        crate::foreground::parse_procargs(&buffer[..size.min(space)])
    })
}

/// Reads the value `mib` names into `out`; how many bytes it took, `None` when the system refused.
#[cfg(target_vendor = "apple")]
fn sysctl(mib: &mut [libc::c_int], out: &mut [u8]) -> Option<usize> {
    let names = libc::c_uint::try_from(mib.len()).ok()?;
    let mut size = out.len();
    // SAFETY: mib holds `names` integers, `out` holds `size` bytes and sysctl writes no more than that into it.
    let status = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            names,
            out.as_mut_ptr().cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (status == 0).then_some(size)
}

#[cfg(target_vendor = "apple")]
/// The most bytes a process's arguments and environment take, which is what `KERN_PROCARGS2` needs room for.
fn argument_space() -> Option<usize> {
    static SPACE: OnceLock<Option<usize>> = OnceLock::new();
    *SPACE.get_or_init(|| {
        let mut value = [0u8; size_of::<libc::c_int>()];
        sysctl(&mut [libc::CTL_KERN, libc::KERN_ARGMAX], &mut value)?;
        usize::try_from(libc::c_int::from_ne_bytes(value)).ok()
    })
}

/// Sends `signal` to every process in group `group`.
pub(crate) fn signal_group(group: i32, signal: libc::c_int) {
    if group > 1 {
        ide_core::system::signal_group(group, signal);
    }
}

/// Tells the PTY its size, which sends the foreground job SIGWINCH.
pub(crate) fn set_window_size(master: &File, size: &libc::winsize) -> io::Result<()> {
    let size = Winsize {
        ws_row: size.ws_row,
        ws_col: size.ws_col,
        ws_xpixel: size.ws_xpixel,
        ws_ypixel: size.ws_ypixel,
    };
    Ok(rustix::termios::tcsetwinsize(master, size)?)
}

/// Whether `file` can be read, or is hung up, within `milliseconds`; false when the time ran out.
pub(crate) fn wait_readable(file: &std::fs::File, milliseconds: i32) -> bool {
    let mut wanted = [PollFd::new(file, PollFlags::IN)];
    let timeout = (milliseconds >= 0).then(|| Timespec {
        tv_sec: i64::from(milliseconds / 1000),
        tv_nsec: (milliseconds % 1000 * 1_000_000).into(),
    });
    match rustix::event::poll(&mut wanted, timeout.as_ref()) {
        Ok(ready) => ready > 0,
        Err(error) => error != rustix::io::Errno::INTR,
    }
}

/// Whether the terminal whose master side is `master` reads a line without echoing it, as `sudo`, `ssh` and `read -s`
/// switch it to for a password.
pub(crate) fn reads_hidden_line(master: &File) -> bool {
    terminal_settings(master.as_fd()).is_some_and(|settings| {
        settings.local_modes.contains(LocalModes::ICANON) && !settings.local_modes.contains(LocalModes::ECHO)
    })
}

/// The settings of the terminal `fd` refers to, `None` where it is no terminal.
pub(crate) fn terminal_settings(fd: BorrowedFd<'_>) -> Option<Termios> {
    rustix::termios::tcgetattr(fd).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn the_arguments_split_at_zero_bytes() {
        assert_eq!(
            split_arguments(b"/bin/sh\0-c\0\0echo hi\0"),
            Some(vec!["/bin/sh".into(), "-c".into(), String::new(), "echo hi".into()])
        );
        assert_eq!(split_arguments(b""), None);
    }

    #[test]
    fn the_kept_room_holds_only_what_the_process_asked_about_started_with() {
        let mut long = std::process::Command::new("/bin/sh")
            .args(["-c", "sleep 30; :", &"x".repeat(4096)])
            .spawn()
            .expect("sh starts");
        let mut short = std::process::Command::new("/bin/sleep")
            .arg("31")
            .spawn()
            .expect("sleep starts");
        let id = |child: &std::process::Child| i32::try_from(child.id()).expect("a pid");
        // The system may take a moment to show a new process's arguments.
        let wait = |pid: i32, expected: usize| {
            (0..200)
                .find_map(|_| {
                    let found = arguments(pid).filter(|args| args.len() == expected);
                    if found.is_none() {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    found
                })
                .expect("the arguments")
        };
        let first = wait(id(&long), 4);
        assert_eq!(first[3].len(), 4096);
        assert_eq!(
            wait(id(&short), 2),
            ["/bin/sleep", "31"],
            "nothing left of the longer arguments before"
        );
        let _ = long.kill();
        let _ = short.kill();
        let _ = long.wait();
        let _ = short.wait();
    }
}
