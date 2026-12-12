//! The reaper's queue on Linux: an epoll set with one pidfd per watched process, which turns readable when it ends.

use std::collections::HashMap;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::Mutex;
use std::time::Duration;

use ide_core::LockIgnoringPoison;

/// How many endings one call to epoll_wait hands over at most.
const BATCH: usize = 16;

pub(super) struct Queue {
    epoll: OwnedFd,
    /// Closing a pidfd also takes it out of the epoll set.
    watched: Mutex<HashMap<libc::pid_t, OwnedFd>>,
}

impl Queue {
    pub(super) fn open() -> io::Result<Queue> {
        // SAFETY: epoll_create1 takes only flags and returns a new descriptor or -1.
        let fd = unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Queue {
            // SAFETY: The descriptor was just opened here and nothing else knows it.
            epoll: unsafe { OwnedFd::from_raw_fd(fd) },
            watched: Mutex::new(HashMap::new()),
        })
    }

    /// Asks the queue to report the end of `pid` once; ESRCH when no such process is left.
    pub(super) fn arm(&self, pid: libc::pid_t) -> io::Result<()> {
        let key = u64::try_from(pid).map_err(|_| io::Error::from_raw_os_error(libc::ESRCH))?;
        let fd = ide_core::system::pidfd(pid)?;
        let mut event = libc::epoll_event {
            events: libc::EPOLLIN.cast_unsigned(),
            u64: key,
        };
        // SAFETY: Both descriptors are open, and epoll_ctl reads the one live event.
        let status = unsafe {
            libc::epoll_ctl(
                self.epoll.as_raw_fd(),
                libc::EPOLL_CTL_ADD,
                fd.as_raw_fd(),
                &raw mut event,
            )
        };
        if status < 0 {
            return Err(io::Error::last_os_error());
        }
        self.watched.lock_ignoring_poison().insert(pid, fd);
        Ok(())
    }

    pub(super) fn disarm(&self, pid: libc::pid_t) {
        self.watched.lock_ignoring_poison().remove(&pid);
    }

    /// The processes that ended, waiting at most `timeout`; empty when none did in time.
    pub(super) fn wait(&self, timeout: Duration) -> io::Result<Vec<libc::pid_t>> {
        let mut events = [libc::epoll_event { events: 0, u64: 0 }; BATCH];
        let capacity = libc::c_int::try_from(BATCH).unwrap_or(1);
        let milliseconds = libc::c_int::try_from(timeout.as_millis()).unwrap_or(libc::c_int::MAX);
        // SAFETY: The event list holds `capacity` events and outlives the call, which writes at most that many.
        let count = unsafe { libc::epoll_wait(self.epoll.as_raw_fd(), events.as_mut_ptr(), capacity, milliseconds) };
        let count = usize::try_from(count).map_err(|_| io::Error::last_os_error())?;
        let ended: Vec<libc::pid_t> = events[..count.min(BATCH)]
            .iter()
            .filter_map(|event| libc::pid_t::try_from({ event.u64 }).ok())
            .collect();
        let mut watched = self.watched.lock_ignoring_poison();
        for pid in &ended {
            watched.remove(pid);
        }
        Ok(ended)
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::time::Instant;

    use super::*;

    #[test]
    fn an_ended_process_is_reported_once_and_a_reaped_one_cannot_be_armed() {
        let queue = Queue::open().unwrap();
        let mut child = Command::new("/bin/sh").args(["-c", "sleep 0.1"]).spawn().unwrap();
        let pid = libc::pid_t::try_from(child.id()).unwrap();
        queue.arm(pid).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        let mut ended = Vec::new();
        while ended.is_empty() && Instant::now() < until {
            ended = queue.wait(Duration::from_millis(100)).unwrap();
        }
        assert_eq!(ended, [pid]);
        assert!(
            queue.wait(Duration::from_millis(50)).unwrap().is_empty(),
            "reported once"
        );
        child.wait().unwrap();
        let error = queue.arm(pid).unwrap_err();
        assert_eq!(error.raw_os_error(), Some(libc::ESRCH));
    }

    #[test]
    fn a_disarmed_process_is_not_reported() {
        let queue = Queue::open().unwrap();
        let mut child = Command::new("/bin/sh").args(["-c", "sleep 0.05"]).spawn().unwrap();
        let pid = libc::pid_t::try_from(child.id()).unwrap();
        queue.arm(pid).unwrap();
        queue.disarm(pid);
        child.wait().unwrap();
        assert!(queue.wait(Duration::from_millis(100)).unwrap().is_empty());
    }
}
