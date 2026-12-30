//! The process table through `/proc`.

use std::os::fd::OwnedFd;
use std::path::PathBuf;

/// The fields of `/proc/<pid>/stat` the app reads.
#[derive(Debug, PartialEq, Eq)]
struct Stat {
    state: char,
    parent: u32,
    group: u32,
    /// Clock ticks after boot.
    started: u64,
}

/// The fields of a `/proc/<pid>/stat` line; the name in parentheses may hold spaces and parentheses itself, so the
/// fields are counted from the last `)`.
fn parse_stat(text: &str) -> Option<Stat> {
    let after = &text[text.rfind(')')? + 1..];
    let mut fields = after.split_ascii_whitespace();
    let state = fields.next()?.chars().next()?;
    let parent = fields.next()?.parse().ok()?;
    let group = fields.next()?.parse().ok()?;
    let started = fields.nth(16)?.parse().ok()?;
    Some(Stat {
        state,
        parent,
        group,
        started,
    })
}

fn stat(pid: u32) -> Option<Stat> {
    let bytes = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
    parse_stat(&String::from_utf8_lossy(&bytes))
}

/// Every process the system shows, with its stat.
fn all() -> impl Iterator<Item = (u32, Stat)> {
    std::fs::read_dir("/proc").into_iter().flatten().filter_map(|entry| {
        let pid: u32 = entry.ok()?.file_name().to_str()?.parse().ok()?;
        Some((pid, stat(pid)?))
    })
}

/// The processes as one reading of `/proc` found them, for several questions at once: each reading asks for every
/// process of the system.
pub struct Processes(Vec<(u32, Stat)>);

impl Processes {
    pub fn now() -> Processes {
        Processes(all().collect())
    }

    /// The members of the process group `group`.
    pub fn group_members(&self, group: i32) -> Vec<i32> {
        let Some(group) = u32::try_from(group).ok().filter(|&group| group != 0) else {
            return Vec::new();
        };
        (self.0.iter())
            .filter(|(_, stat)| stat.group == group)
            .filter_map(|(pid, _)| i32::try_from(*pid).ok())
            .collect()
    }

    /// The processes `parent` started that ran then.
    pub fn children(&self, parent: u32) -> Vec<u32> {
        (self.0.iter())
            .filter(|(_, stat)| stat.parent == parent)
            .map(|(pid, _)| *pid)
            .collect()
    }
}

pub fn group_members(group: i32) -> Vec<i32> {
    Processes::now().group_members(group)
}

/// The resident memory of a live process, in bytes, which stands in for macOS's physical footprint.
pub fn physical_footprint(pid: u32) -> Option<u64> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    resident(&text)
}

/// The `VmRSS` line of a `/proc/<pid>/status`, in bytes.
fn resident(status: &str) -> Option<u64> {
    let line = status.lines().find_map(|line| line.strip_prefix("VmRSS:"))?;
    let kilobytes: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    kilobytes.checked_mul(1024)
}

/// The processes `parent` started that still run.
pub fn children(parent: u32) -> Vec<u32> {
    Processes::now().children(parent)
}

/// The short name the system keeps for `pid`, as `ps` shows it without arguments.
pub fn name(pid: i32) -> Option<String> {
    let bytes = std::fs::read(format!("/proc/{pid}/comm")).ok()?;
    let name = String::from_utf8_lossy(&bytes).trim_end_matches('\n').to_owned();
    (!name.is_empty()).then_some(name)
}

/// The arguments `pid` was started with, `None` when the system does not tell (a kernel thread, a zombie); `buffer`
/// is the room macOS needs for them.
pub fn arguments(pid: i32, _buffer: &mut Vec<u8>) -> Option<Vec<String>> {
    split_arguments(&std::fs::read(format!("/proc/{pid}/cmdline")).ok()?)
}

/// The arguments in a `/proc/<pid>/cmdline`, each ended by a zero byte.
fn split_arguments(bytes: &[u8]) -> Option<Vec<String>> {
    let bytes = bytes.strip_suffix(&[0]).unwrap_or(bytes);
    (!bytes.is_empty()).then(|| {
        bytes
            .split(|&byte| byte == 0)
            .map(|argument| String::from_utf8_lossy(argument).into_owned())
            .collect()
    })
}

/// The working directory of `pid`, where the system tells (not for another user's process).
pub fn working_directory(pid: i32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

/// A descriptor of `pid`, closed on exec, that turns readable once it ends; ESRCH when no such process is left.
pub fn pidfd(pid: i32) -> std::io::Result<OwnedFd> {
    let pid = rustix::process::Pid::from_raw(pid.max(0)).ok_or(rustix::io::Errno::INVAL)?;
    Ok(rustix::process::pidfd_open(pid, rustix::process::PidfdFlags::empty())?)
}

/// When `pid` started, in microseconds since 1970, which together with the number names one process for good.
pub fn start_time(pid: u32) -> Option<u64> {
    status(pid).map(|status| status.started)
}

/// What the system keeps about `pid`.
pub fn status(pid: u32) -> Option<super::Status> {
    let stat = stat(pid)?;
    Some(super::Status {
        started: microseconds(boot_time()?, stat.started, ticks_per_second()?)?,
        parent: stat.parent,
        group: stat.group,
        zombie: stat.state == 'Z',
        stopped: stat.state == 'T',
    })
}

/// `ticks` after a boot at `boot` seconds since 1970, in microseconds since 1970.
fn microseconds(boot: u64, ticks: u64, per_second: u64) -> Option<u64> {
    let after = ticks.checked_mul(1_000_000)?.checked_div(per_second)?;
    boot.checked_mul(1_000_000)?.checked_add(after)
}

/// When the system booted, in seconds since 1970.
fn boot_time() -> Option<u64> {
    parse_boot_time(&std::fs::read_to_string("/proc/stat").ok()?)
}

fn parse_boot_time(stat: &str) -> Option<u64> {
    stat.lines()
        .find_map(|line| line.strip_prefix("btime "))?
        .trim()
        .parse()
        .ok()
}

fn ticks_per_second() -> Option<u64> {
    Some(rustix::param::clock_ticks_per_second()).filter(|&ticks| ticks > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stat_line_is_read_past_a_name_with_spaces_and_parentheses() {
        let line =
            "4242 (a) b (c) S 17 4240 4240 0 -1 4194560 120 0 0 0 1 2 0 0 20 0 1 0 98765 1000 200 18446744073709551615";
        assert_eq!(
            parse_stat(line),
            Some(Stat {
                state: 'S',
                parent: 17,
                group: 4240,
                started: 98765,
            })
        );
        assert_eq!(parse_stat("4242 (cut"), None);
    }

    #[test]
    fn the_arguments_split_at_zero_bytes() {
        assert_eq!(
            split_arguments(b"/bin/sh\0-c\0\0echo hi\0"),
            Some(vec!["/bin/sh".into(), "-c".into(), String::new(), "echo hi".into()])
        );
        assert_eq!(split_arguments(b""), None);
    }

    #[test]
    fn boot_time_and_ticks_make_microseconds_since_1970() {
        assert_eq!(
            parse_boot_time("cpu  1 2 3\nbtime 1700000000\nprocesses 9\n"),
            Some(1_700_000_000)
        );
        assert_eq!(parse_boot_time("cpu 1 2 3\n"), None);
        assert_eq!(microseconds(10, 250, 100), Some(12_500_000));
        assert_eq!(microseconds(10, 250, 0), None);
    }

    #[test]
    fn the_resident_size_comes_in_bytes() {
        assert_eq!(
            resident("Name:\tsh\nVmRSS:\t    1234 kB\nThreads:\t1\n"),
            Some(1234 * 1024)
        );
        assert_eq!(resident("Name:\tkthreadd\n"), None);
    }

    #[test]
    fn the_own_process_shows_its_parent_folder_and_memory() {
        let own = std::process::id();
        let status = status(own).unwrap();
        assert_eq!(status.parent, std::os::unix::process::parent_id());
        assert!(!status.zombie);
        assert_eq!(
            working_directory(i32::try_from(own).unwrap()),
            std::env::current_dir().ok()
        );
        assert!(physical_footprint(own).is_some_and(|bytes| bytes > 0));
    }
}
