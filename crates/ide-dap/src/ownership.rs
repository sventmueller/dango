//! Ending a launched program that outlived its adapter, with its process group (Review C7). The app's own group and
//! programs the session does not own are never signalled; callers decide ownership before they call this.

use std::time::Duration;

/// Whether a process numbered `pid` exists.
pub(crate) fn alive(pid: u32) -> bool {
    libc::pid_t::try_from(pid).is_ok_and(|pid| pid > 0 && ide_core::system::send_signal(pid, 0).is_ok())
}

/// Sends SIGTERM to `pid`'s process group, or to `pid` alone when it shares the app's group, and SIGKILL after
/// `grace` if it is still there.
pub(crate) fn end_program(pid: u32, grace: Duration) {
    if !alive(pid) {
        return;
    }
    signal(pid, libc::SIGTERM);
    ide_core::thread::detach_or_run("dap-end-program", move || {
        let step = Duration::from_millis(50);
        let mut waited = Duration::ZERO;
        while waited < grace {
            if !alive(pid) {
                return;
            }
            std::thread::sleep(step);
            waited += step;
        }
        if alive(pid) {
            signal(pid, libc::SIGKILL);
        }
    });
}

fn signal(pid: u32, signal: i32) {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return;
    };
    if pid <= 1 {
        return;
    }
    let own = rustix::process::getpgid(None).ok();
    let group = rustix::process::Pid::from_raw(pid)
        .and_then(|pid| rustix::process::getpgid(Some(pid)).ok())
        .filter(|&group| group.as_raw_pid() > 1 && Some(group) != own);
    let target = group.map_or(pid, |group| -group.as_raw_pid());
    // The target is the program's group, or the program alone when its group is the app's, so the app never signals
    // itself.
    if let Err(error) = ide_core::system::send_signal(target, signal)
        && error.raw_os_error() != Some(libc::ESRCH)
    {
        ide_core::diag::report("ending a debugged program", error);
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::CommandExt;
    use std::process::Command;

    use super::*;

    #[test]
    fn a_program_in_a_group_of_its_own_goes_with_its_group() {
        let mut leader = Command::new("/bin/sh")
            .args(["-c", "sleep 30 & echo started; wait"])
            .process_group(0)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let pid = leader.id();
        let mut started = String::new();
        std::io::BufRead::read_line(
            &mut std::io::BufReader::new(leader.stdout.take().unwrap()),
            &mut started,
        )
        .unwrap();
        assert_eq!(started, "started\n");
        end_program(pid, Duration::from_millis(300));
        ide_core::testing::eventually(Duration::from_secs(5), "the group's leader outlived the end", || {
            leader.try_wait().unwrap().is_some()
        });
    }
}
