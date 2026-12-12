//! The reaper's queue on macOS: a kqueue with one `EVFILT_PROC` filter per watched process.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::Duration;

/// How many endings one call to kevent hands over at most.
const BATCH: usize = 16;

pub(super) struct Queue {
    fd: OwnedFd,
}

impl Queue {
    pub(super) fn open() -> io::Result<Queue> {
        // SAFETY: kqueue takes no arguments and returns a new descriptor or -1.
        let fd = unsafe { libc::kqueue() };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Queue {
            // SAFETY: The descriptor was just opened here and nothing else knows it.
            fd: unsafe { OwnedFd::from_raw_fd(fd) },
        })
    }

    /// Asks the queue to report the end of `pid` once.
    pub(super) fn arm(&self, pid: libc::pid_t) -> io::Result<()> {
        let change = change(pid, libc::EV_ADD | libc::EV_ONESHOT);
        // SAFETY: The change list is one live kevent and the event list is empty, so kevent reads one and writes none;
        // an error comes back through errno.
        let status = unsafe {
            libc::kevent(
                self.fd.as_raw_fd(),
                &raw const change,
                1,
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
            )
        };
        if status < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub(super) fn disarm(&self, pid: libc::pid_t) {
        let change = change(pid, libc::EV_DELETE);
        // SAFETY: As in `arm`; a filter that already fired and is gone only makes the call fail.
        unsafe {
            libc::kevent(
                self.fd.as_raw_fd(),
                &raw const change,
                1,
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
            )
        };
    }

    /// The processes that ended, waiting at most `timeout`; empty when none did in time.
    pub(super) fn wait(&self, timeout: Duration) -> io::Result<Vec<libc::pid_t>> {
        let mut events = [change(0, 0); BATCH];
        let timeout = libc::timespec {
            tv_sec: libc::time_t::try_from(timeout.as_secs()).unwrap_or(10),
            tv_nsec: 0,
        };
        let capacity = libc::c_int::try_from(BATCH).unwrap_or(1);
        // SAFETY: The event list holds `capacity` kevents and outlives the call, which writes at most that many; the
        // change list is empty and the timeout a live value.
        let count = unsafe {
            libc::kevent(
                self.fd.as_raw_fd(),
                std::ptr::null(),
                0,
                events.as_mut_ptr(),
                capacity,
                &raw const timeout,
            )
        };
        let count = usize::try_from(count).map_err(|_| io::Error::last_os_error())?;
        Ok(events[..count.min(BATCH)]
            .iter()
            .filter(|event| event.filter == libc::EVFILT_PROC && event.fflags & libc::NOTE_EXIT != 0)
            .filter_map(|event| libc::pid_t::try_from(event.ident).ok())
            .collect())
    }
}

fn change(pid: libc::pid_t, flags: u16) -> libc::kevent {
    libc::kevent {
        ident: usize::try_from(pid).unwrap_or(0),
        filter: libc::EVFILT_PROC,
        flags,
        fflags: libc::NOTE_EXIT,
        data: 0,
        udata: std::ptr::null_mut(),
    }
}
