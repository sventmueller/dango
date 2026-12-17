//! The reaper's queue on Linux: an epoll set with one pidfd per watched process, which turns readable when it ends.

use std::collections::HashMap;
use std::io;
use std::os::fd::OwnedFd;
use std::sync::Mutex;
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use rustix::event::{Timespec, epoll};

/// How many endings one call to epoll_wait hands over at most.
const BATCH: usize = 16;

pub(super) struct Queue {
    epoll: OwnedFd,
    /// Closing a pidfd also takes it out of the epoll set.
    watched: Mutex<HashMap<libc::pid_t, OwnedFd>>,
}

impl Queue {
    pub(super) fn open() -> io::Result<Queue> {
        Ok(Queue {
            epoll: epoll::create(epoll::CreateFlags::CLOEXEC)?,
            watched: Mutex::new(HashMap::new()),
        })
    }

    /// Asks the queue to report the end of `pid` once; ESRCH when no such process is left.
    pub(super) fn arm(&self, pid: libc::pid_t) -> io::Result<()> {
        let key = u64::try_from(pid).map_err(|_| io::Error::from_raw_os_error(libc::ESRCH))?;
        let fd = ide_core::system::pidfd(pid)?;
        epoll::add(&self.epoll, &fd, epoll::EventData::new_u64(key), epoll::EventFlags::IN)?;
        self.watched.lock_ignoring_poison().insert(pid, fd);
        Ok(())
    }

    pub(super) fn disarm(&self, pid: libc::pid_t) {
        self.watched.lock_ignoring_poison().remove(&pid);
    }

    /// The processes that ended, waiting at most `timeout`; empty when none did in time.
    pub(super) fn wait(&self, timeout: Duration) -> io::Result<Vec<libc::pid_t>> {
        let empty = epoll::Event {
            flags: epoll::EventFlags::empty(),
            data: epoll::EventData::new_u64(0),
        };
        let mut events = [empty; BATCH];
        let milliseconds = libc::c_int::try_from(timeout.as_millis()).unwrap_or(libc::c_int::MAX);
        let timeout = Timespec {
            tv_sec: i64::from(milliseconds / 1000),
            tv_nsec: (milliseconds % 1000 * 1_000_000).into(),
        };
        let count = epoll::wait(&self.epoll, &mut events, Some(&timeout))?;
        let ended: Vec<libc::pid_t> = events[..count.min(BATCH)]
            .iter()
            .filter_map(|event| libc::pid_t::try_from({ event.data }.u64()).ok())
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
