//! The calls into the C library: the foreground group, process arguments, signals, the PTY's window size and the host
//! name; what concerns any process is in `ide_core::system`.

use std::fs::File;
use std::io;
use std::os::fd::{AsFd, BorrowedFd};

use rustix::event::{PollFd, PollFlags, Timespec};
use rustix::termios::{LocalModes, Termios, Winsize};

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

/// The arguments `pid` was started with, `None` when the system does not tell.
#[cfg(target_os = "linux")]
pub(crate) fn arguments(pid: i32) -> Option<Vec<String>> {
    ide_core::system::arguments(pid, &mut Vec::new())
}

/// The arguments `pid` was started with, `None` when the system does not tell.
#[cfg(target_vendor = "apple")]
pub(crate) fn arguments(pid: i32) -> Option<Vec<String>> {
    ARGUMENTS.with(|buffer| ide_core::system::arguments(pid, &mut *buffer.try_borrow_mut().ok()?))
}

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

/// Waits until `file` can be read or is hung up; false once `wake` can be read or its other end is closed.
pub(crate) fn wait_readable_unless(file: &File, wake: &io::PipeReader) -> bool {
    let mut wanted = [PollFd::new(file, PollFlags::IN), PollFd::new(wake, PollFlags::IN)];
    loop {
        match rustix::event::poll(&mut wanted, None) {
            Ok(_) => {
                let [_, wake] = &wanted;
                return wake.revents().is_empty();
            }
            Err(rustix::io::Errno::INTR) => {}
            // The read that follows meets what is wrong with the file.
            Err(_) => return true,
        }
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
            ide_core::testing::eventually_ok(std::time::Duration::from_secs(10), || {
                arguments(pid)
                    .filter(|args| args.len() == expected)
                    .ok_or("the arguments")
            })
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
