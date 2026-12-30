//! What the system says about processes the app did not necessarily start: whether one or a group is still there,
//! the members of a group, the children of a process, its short name, its arguments and when it started.

use rustix::io::Errno;
use rustix::process::Signal;

/// Whether a process numbered `pid` exists, also one of another user that the app may not signal.
pub fn exists(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    answered(&send_signal(pid, 0))
}

/// Whether any process is left in the group numbered `group`; groups 0 and 1 are never the app's.
pub fn group_exists(group: i32) -> bool {
    if group <= 1 {
        return false;
    }
    answered(&send_signal(-group, 0))
}

/// Sends `signal` to `target` as `kill(2)` addresses it, a negative number naming a process group, and signal 0 only
/// asking whether the target is there; -1, which would reach every process the user may signal, is refused.
pub fn send_signal(target: libc::pid_t, signal: libc::c_int) -> std::io::Result<()> {
    use rustix::process::{self, Pid};
    if target == -1 {
        return Err(Errno::INVAL.into());
    }
    let signal = named(signal)?;
    let sent = match target {
        0 => signal.map_or_else(
            process::test_kill_current_process_group,
            process::kill_current_process_group,
        ),
        1.. => {
            let pid = Pid::from_raw(target).ok_or(Errno::SRCH)?;
            signal.map_or_else(
                || process::test_kill_process(pid),
                |signal| process::kill_process(pid, signal),
            )
        }
        _ => {
            let group = target.checked_neg().and_then(Pid::from_raw).ok_or(Errno::SRCH)?;
            signal.map_or_else(
                || process::test_kill_process_group(group),
                |signal| process::kill_process_group(group, signal),
            )
        }
    };
    Ok(sent?)
}

/// The signal numbered `signal`, `None` for 0, which only asks; EINVAL for a number the system has no name for.
fn named(signal: libc::c_int) -> Result<Option<Signal>, Errno> {
    match signal {
        0 => Ok(None),
        _ => Signal::from_named_raw(signal).map(Some).ok_or(Errno::INVAL),
    }
}

pub fn user_id() -> libc::uid_t {
    rustix::process::getuid().as_raw()
}

/// What `kill(…, 0)` answering `result` says about the target: EPERM means it is there and only refuses the signal.
fn answered(result: &std::io::Result<()>) -> bool {
    match result {
        Ok(()) => true,
        Err(error) => Errno::from_io_error(error) == Some(Errno::PERM),
    }
}

#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_vendor = "apple")]
pub use apple::{
    Processes, arguments, children, group_members, name, physical_footprint, start_time, status, working_directory,
};
#[cfg(target_os = "linux")]
pub use linux::{
    Processes, arguments, children, group_members, name, physical_footprint, pidfd, start_time, status,
    working_directory,
};

/// The arguments in a `KERN_PROCARGS2` buffer: the argument count, the executable path, padding, then the arguments.
pub fn parse_procargs(buffer: &[u8]) -> Option<Vec<String>> {
    let count_bytes: [u8; 4] = buffer.get(..4)?.try_into().ok()?;
    let count = usize::try_from(i32::from_ne_bytes(count_bytes)).ok()?;
    let rest = &buffer[4..];
    let path_end = rest.iter().position(|&b| b == 0)?;
    let args_start = path_end + rest[path_end..].iter().position(|&b| b != 0)?;
    let args: Vec<String> = rest[args_start..]
        .split(|&b| b == 0)
        .take(count)
        .map(|arg| String::from_utf8_lossy(arg).into_owned())
        .collect();
    (args.len() == count && count > 0).then_some(args)
}

/// What the system keeps about a live or ended but unreaped process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    /// When it started, as [`start_time`] tells it.
    pub started: u64,
    pub parent: u32,
    pub group: u32,
    /// Whether it ended and waits to be reaped.
    pub zombie: bool,
    /// Whether a signal stopped it until another lets it go on.
    pub stopped: bool,
}

/// Lets this process change its terminal while another group is in front, for which the system would stop it otherwise.
/// Children begun from then on ignore SIGTTOU as well.
pub fn reach_for_terminal_from_behind() {
    // SAFETY: Ignoring a signal installs no handler, so no code runs where a signal may interrupt it.
    unsafe { libc::signal(libc::SIGTTOU, libc::SIG_IGN) };
}

/// Sends `signal` to every process in group `group`; a group that is gone already is no error.
pub fn signal_group(group: i32, signal: i32) {
    // rustix addresses every process for group 1, as kill(-1) does.
    if group <= 1 {
        return;
    }
    let Some(group) = rustix::process::Pid::from_raw(group) else {
        return;
    };
    let _ = match named(signal) {
        Ok(Some(signal)) => rustix::process::kill_process_group(group, signal),
        Ok(None) => rustix::process::test_kill_process_group(group),
        Err(_) => return,
    };
}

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

/// This host's name, as other hosts and shared services tell it apart.
pub fn host_name() -> String {
    rustix::system::uname().nodename().to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    use super::*;

    #[test]
    fn a_process_that_refuses_signals_still_exists() {
        let refused = |errno| Err(std::io::Error::from_raw_os_error(errno));
        assert!(answered(&refused(libc::EPERM)));
        assert!(!answered(&refused(libc::ESRCH)));
        assert!(answered(&Ok(())));
        assert!(send_signal(-1, 0).is_err(), "every process is never a target");
        assert!(exists(1), "launchd belongs to root, so asking it gives EPERM");
    }

    #[test]
    fn procargs_are_read_past_the_executable_path_and_its_padding() {
        let mut buffer = 2i32.to_ne_bytes().to_vec();
        buffer.extend_from_slice(b"/usr/local/bin/node\0\0\0\0node\0/opt/claude\0PATH=/bin\0");
        assert_eq!(
            parse_procargs(&buffer),
            Some(vec!["node".to_string(), "/opt/claude".to_string()])
        );
        assert_eq!(parse_procargs(&[1, 0]), None);
        let mut short = 3i32.to_ne_bytes().to_vec();
        short.extend_from_slice(b"/bin/x\0x\0");
        assert_eq!(parse_procargs(&short), None);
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
        let at_once = Processes::now();
        let same = at_once.children(pid).len() == children.len()
            && at_once.group_members(i32::try_from(pid).unwrap()).len() == group.len();
        let sleeping = children
            .iter()
            .any(|&child| i32::try_from(child).ok().and_then(name).as_deref() == Some("sleep"));
        // SAFETY: Ends the test's own process group, which it started just now.
        unsafe { libc::killpg(libc::pid_t::try_from(pid).unwrap(), libc::SIGKILL) };
        let _ = parent.wait();
        assert_eq!(children.len(), 260);
        assert!(same, "one reading answers both questions alike");
        assert_eq!(group.len(), 261, "the shell and its sleeps");
        assert!(sleeping, "the children go by their program's name");
    }
}
