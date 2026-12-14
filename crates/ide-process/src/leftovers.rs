//! The process groups of long-lived children kept in a folder, so that the next launch after a crash ends those that
//! still run: a crashed app leaves its agents, language servers, gates and dev servers in groups of their own, which
//! nothing else ends. Each running app keeps a file of its own named after itself, so a second instance on the same
//! folder never ends the first one's processes. A group is ended only while its leader is the very process recorded,
//! known by its number and start time, so a number the system handed out again is left alone.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockIgnoringPoison;

use crate::supervisor::Origin;
use crate::{Event, Kind, ProcessId, Subscription, Supervisor};

/// How long a group left from the last run has after SIGTERM before it gets SIGKILL.
const GRACE: Duration = Duration::from_secs(2);

/// A process known for good: its number and when it started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Known {
    pid: u32,
    started: u64,
}

impl Known {
    /// Whether `pid` is still the process that started at `started`.
    fn alive(self) -> bool {
        self.pid > 1 && ide_core::system::start_time(self.pid) == Some(self.started)
    }

    /// The name of the file of the app that is this process.
    fn file_name(self) -> String {
        format!("{}-{}", self.pid, self.started)
    }

    fn from_file_name(name: &str) -> Option<Known> {
        let (pid, started) = name.split_once('-')?;
        Some(Known {
            pid: pid.parse().ok()?,
            started: started.parse().ok()?,
        })
    }
}

struct State {
    file: PathBuf,
    /// The leaders of the recorded groups, whose numbers are the groups' too.
    groups: BTreeMap<ProcessId, Known>,
    /// Whether a write of the file waits on the upkeep lane.
    scheduled: bool,
}

/// Ends, on a thread of its own, the groups that apps which used `folder` and are gone left running, then keeps the
/// groups `supervisor` starts for long-lived processes in a file of this app's in `folder`, until the subscription is
/// dropped. The folder comes from the caller, such as one in its data folder.
pub fn record(supervisor: &Supervisor, folder: &Path) -> Subscription {
    let me = Known {
        pid: std::process::id(),
        started: ide_core::system::start_time(std::process::id()).unwrap_or_default(),
    };
    let state = Arc::new(Mutex::new(State {
        file: folder.join(me.file_name()),
        groups: BTreeMap::new(),
        scheduled: false,
    }));
    let heard = state.clone();
    let subscription = supervisor.subscribe(move |event| changed(&heard, event));
    let folder = folder.to_path_buf();
    ide_core::thread::detach_or_run("leftover-processes", move || end_left_by_others(&folder, me, GRACE));
    subscription
}

/// Whether processes of `kind` live long enough, and outside a quit's reach after a crash, to be recorded.
fn long_lived(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Agent | Kind::LanguageServer | Kind::Gate | Kind::DevServer | Kind::DebugAdapter
    )
}

fn changed(state: &Arc<Mutex<State>>, event: &Event) {
    let touched = match event {
        Event::Started(info) if long_lived(info.kind) && info.origin == Origin::Started => {
            let Some(started) = ide_core::system::start_time(info.pid) else {
                return;
            };
            let leader = Known { pid: info.pid, started };
            state.lock_ignoring_poison().groups.insert(info.id, leader);
            true
        }
        Event::Ended { id, .. } => state.lock_ignoring_poison().groups.remove(id).is_some(),
        Event::Started(_) => false,
    };
    if touched {
        schedule(state);
    }
}

/// Has the upkeep lane write the file, unless a write waits there already.
fn schedule(state: &Arc<Mutex<State>>) {
    if std::mem::replace(&mut state.lock_ignoring_poison().scheduled, true) {
        return;
    }
    let queued = state.clone();
    if ide_core::lane::UPKEEP.try_run(move || write(&queued)).is_err() {
        // The next change schedules again; until then the file names groups that ended, which the next launch skips.
        state.lock_ignoring_poison().scheduled = false;
    }
}

fn write(state: &Mutex<State>) {
    let (file, text) = {
        let mut locked = state.lock_ignoring_poison();
        locked.scheduled = false;
        (locked.file.clone(), format_leaders(locked.groups.values()))
    };
    let written = if text.is_empty() {
        ide_core::atomic_write::remove(&file)
    } else {
        ide_core::atomic_write::write(&file, text.as_bytes())
    };
    if let Err(error) = written {
        ide_core::diag::report("recording the processes", error);
    }
}

fn format_leaders<'a>(leaders: impl Iterator<Item = &'a Known>) -> String {
    leaders
        .map(|leader| format!("{} {}\n", leader.pid, leader.started))
        .collect()
}

/// The leaders a file names, one `pid start` per line; lines that do not read so are skipped.
fn parse(text: &str) -> Vec<Known> {
    text.lines()
        .filter_map(|line| {
            let (pid, started) = line.trim().split_once(' ')?;
            Some(Known {
                pid: pid.parse().ok()?,
                started: started.parse().ok()?,
            })
        })
        .collect()
}

/// Ends the groups in the files of `folder` whose app is gone, and takes those files away; `me`'s own file and those
/// of apps that still run stay.
fn end_left_by_others(folder: &Path, me: Known, grace: Duration) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut left = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(app) = name.to_str().and_then(Known::from_file_name) else {
            continue;
        };
        if app == me || app.alive() {
            continue;
        }
        let path = entry.path();
        if let Ok(text) = std::fs::read_to_string(&path) {
            left.extend(parse(&text));
        }
        let _ = ide_core::atomic_write::remove(&path);
    }
    end_left(&left, grace);
}

/// Sends SIGTERM to each of `left` still led by its recorded leader and, after `grace`, SIGKILL to those still there.
fn end_left(left: &[Known], grace: Duration) {
    let ours: Vec<i32> = left
        .iter()
        .filter(|leader| leader.alive())
        .filter_map(|leader| i32::try_from(leader.pid).ok())
        .collect();
    if ours.is_empty() {
        return;
    }
    for &group in &ours {
        ide_core::system::signal_group(group, libc::SIGTERM);
    }
    let stubborn: Vec<i32> = ours
        .iter()
        .copied()
        .filter(|&group| !ide_core::system::group_ends_within(group, grace))
        .collect();
    // A group with members keeps its number from being handed out again, so it is still the one recorded.
    for &group in &stubborn {
        ide_core::system::signal_group(group, libc::SIGKILL);
    }
    ide_core::diag::report(
        "ending processes left from the last run",
        format_args!("{} groups, {} of them with SIGKILL", ours.len(), stubborn.len()),
    );
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    use std::process::{Child, Command};
    use std::time::Instant;

    use super::*;

    fn eventually(what: &str, mut done: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < until, "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn known(child: &Child) -> Known {
        Known {
            pid: child.id(),
            started: ide_core::system::start_time(child.id()).unwrap(),
        }
    }

    fn sleeper() -> Child {
        Command::new("/bin/sleep").arg("30").process_group(0).spawn().unwrap()
    }

    #[test]
    fn the_file_reads_back_what_was_written_and_skips_what_it_cannot_read() {
        let leaders = [Known { pid: 12, started: 34 }, Known { pid: 56, started: 78 }];
        let text = format_leaders(leaders.iter());
        assert_eq!(text, "12 34\n56 78\n");
        assert_eq!(parse(&format!("{text}garbage\n9\n-1 2\n")), leaders);
        assert_eq!(Known::from_file_name(&leaders[0].file_name()), Some(leaders[0]));
        assert_eq!(Known::from_file_name(".12-34.tmp"), None);
    }

    #[test]
    fn a_group_whose_leader_started_at_another_time_is_left_alone() {
        let mut child = sleeper();
        let leader = known(&child);
        let recycled = Known {
            started: leader.started + 1,
            ..leader
        };
        end_left(&[recycled], Duration::from_millis(100));
        assert!(
            child.try_wait().unwrap().is_none(),
            "a number handed out again is not ours"
        );
        end_left(&[leader], Duration::from_millis(100));
        assert!(child.wait().unwrap().signal().is_some(), "the recorded leader is ended");
    }

    #[test]
    fn a_group_that_ignores_sigterm_is_killed_after_the_grace() {
        let mut child = Command::new("/bin/sh")
            .args(["-c", "trap '' TERM; sleep 30"])
            .process_group(0)
            .spawn()
            .unwrap();
        // The shell sets its trap right after it starts.
        std::thread::sleep(Duration::from_millis(200));
        end_left(&[known(&child)], Duration::from_millis(200));
        assert_eq!(child.wait().unwrap().signal(), Some(libc::SIGKILL));
    }

    #[test]
    fn only_the_groups_of_an_app_that_is_gone_are_ended() {
        let dir = ide_core::testing::scratch("leftovers-apps");
        let mut running_app = sleeper();
        let mut its_server = sleeper();
        let mut crashed_server = sleeper();
        std::fs::write(
            dir.join(known(&running_app).file_name()),
            format_leaders([known(&its_server)].iter()),
        )
        .unwrap();
        let crashed_app = Known { pid: 2, started: 1 };
        let crashed_file = dir.join(crashed_app.file_name());
        std::fs::write(&crashed_file, format_leaders([known(&crashed_server)].iter())).unwrap();
        let me = Known {
            pid: std::process::id(),
            started: 0,
        };
        end_left_by_others(&dir, me, Duration::from_millis(100));
        assert!(crashed_server.wait().unwrap().signal().is_some());
        assert!(!crashed_file.exists());
        assert!(
            its_server.try_wait().unwrap().is_none(),
            "the running app's server stays"
        );
        for child in [&mut running_app, &mut its_server] {
            child.kill().unwrap();
            child.wait().unwrap();
        }
    }

    #[test]
    fn long_lived_processes_are_recorded_until_they_end() {
        let dir = ide_core::testing::scratch("leftovers-record");
        let supervisor = Supervisor::new();
        let _record = record(&supervisor, &dir);
        let mut command = Command::new("/bin/sleep");
        command.arg("30");
        let server = supervisor.spawn(command, Kind::LanguageServer, "sleep").unwrap();
        supervisor
            .spawn(Command::new("/usr/bin/true"), Kind::Tool, "true")
            .unwrap();
        let mine = |dir: &Path| -> Vec<u32> {
            std::fs::read_dir(dir)
                .unwrap()
                .flatten()
                .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
                .flat_map(|text| parse(&text))
                .map(|leader| leader.pid)
                .collect()
        };
        eventually("the server is recorded", || mine(&dir) == [server.pid]);
        supervisor.stop(server.id, Duration::from_millis(100));
        eventually("its end takes the file away", || {
            std::fs::read_dir(&dir).unwrap().count() == 0
        });
    }
}
