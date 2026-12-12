//! What the system says about processes the app did not necessarily start: whether one or a group is still there,
//! the members of a group, the children of a process, its short name and when it started.

/// Whether a process numbered `pid` exists, also one of another user that the app may not signal.
pub fn exists(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: Signal 0 only asks whether the process exists; nothing is delivered.
    let status = unsafe { libc::kill(pid, 0) };
    answered(status, last_error())
}

/// Whether any process is left in the group numbered `group`; groups 0 and 1 are never the app's.
pub fn group_exists(group: i32) -> bool {
    if group <= 1 {
        return false;
    }
    // SAFETY: Signal 0 to a group only asks whether it has members; nothing is delivered, and a number above 1 can
    // never address every process.
    let status = unsafe { libc::kill(-group, 0) };
    answered(status, last_error())
}

fn last_error() -> Option<i32> {
    std::io::Error::last_os_error().raw_os_error()
}

/// What `kill(…, 0)` returning `status` with `errno` says about the target: EPERM means it is there and only refuses
/// the signal.
fn answered(status: libc::c_int, errno: Option<i32>) -> bool {
    status == 0 || errno == Some(libc::EPERM)
}

#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_vendor = "apple")]
pub use apple::{children, group_members, name, physical_footprint, start_time, status, working_directory};
#[cfg(target_os = "linux")]
pub use linux::{children, group_members, name, physical_footprint, pidfd, start_time, status, working_directory};

/// What the system keeps about a live or ended but unreaped process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    /// When it started, as [`start_time`] tells it.
    pub started: u64,
    pub parent: u32,
    pub group: u32,
    /// Whether it ended and waits to be reaped.
    pub zombie: bool,
}

/// Sends `signal` to every process in group `group`; a group that is gone already is no error.
pub fn signal_group(group: i32, signal: i32) {
    if group <= 0 {
        return;
    }
    // SAFETY: killpg only sends a signal; a group that no longer exists makes it fail with ESRCH.
    unsafe { libc::killpg(group, signal) };
}

/// Whether nothing is left in process group `group` within `timeout`.
pub fn group_ends_within(group: i32, timeout: std::time::Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if !group_exists(group) {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    use super::*;

    #[test]
    fn a_process_that_refuses_signals_still_exists() {
        assert!(answered(-1, Some(libc::EPERM)));
        assert!(!answered(-1, Some(libc::ESRCH)));
        assert!(answered(0, None));
        assert!(exists(1), "launchd belongs to root, so asking it gives EPERM");
    }

    #[test]
    fn a_reaped_process_and_its_empty_group_are_gone() {
        let mut child = Command::new("/bin/sleep").arg("0").process_group(0).spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        assert!(!exists(pid));
        assert!(!group_exists(i32::try_from(pid).unwrap()));
        assert!(!group_exists(1) && !group_exists(0) && !group_exists(-5));
    }

    #[test]
    fn a_process_keeps_its_start_time_and_one_that_is_gone_has_none() {
        let own = start_time(std::process::id()).unwrap();
        assert_eq!(start_time(std::process::id()), Some(own));
        let mut child = Command::new("/bin/sleep").arg("5").spawn().unwrap();
        let started = start_time(child.id()).unwrap();
        assert!(started >= own, "a child starts after its parent");
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(start_time(child.id()), None);
    }

    #[test]
    fn more_than_256_children_are_all_listed() {
        let mut parent = Command::new("/bin/sh")
            .args([
                "-c",
                "i=0; while [ $i -lt 260 ]; do /bin/sleep 30 & i=$((i+1)); done; echo ready; wait",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(parent.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let pid = parent.id();
        let children = children(pid);
        let group = group_members(i32::try_from(pid).unwrap());
        let sleeping = children
            .iter()
            .any(|&child| i32::try_from(child).ok().and_then(name).as_deref() == Some("sleep"));
        // SAFETY: Ends the test's own process group, which it started just now.
        unsafe { libc::killpg(libc::pid_t::try_from(pid).unwrap(), libc::SIGKILL) };
        let _ = parent.wait();
        assert_eq!(children.len(), 260);
        assert_eq!(group.len(), 261, "the shell and its sleeps");
        assert!(sleeping, "the children go by their program's name");
    }
}
