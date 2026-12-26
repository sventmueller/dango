//! The process groups of long-lived children kept in a folder, so that the next launch after a crash ends those that
//! still run: a crashed app leaves its agents, language servers, gates and dev servers in groups of their own, which
//! nothing else ends. Each running app keeps a file of its own named after itself, so a second instance on the same
//! folder never ends the first one's processes. A group is ended only while its leader is the very process recorded,
//! known by its number and start time, so a number the system handed out again is left alone. What an agent starts in
//! groups of their own, such as MCP servers and watchers, is recorded beside it while its parents up to the agent run;
//! a daemon that cut itself loose is not, as it means to outlive the agent.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::{LockIgnoringPoison, LockRepairing};

use crate::agent_tree::AgentTree;
use crate::supervisor::{Origin, WeakSupervisor};
use crate::{Event, Kind, ProcessId, Subscription, Supervisor};

/// How long a group left from the last run has after SIGTERM before it gets SIGKILL.
const GRACE: Duration = Duration::from_secs(2);

/// How often the groups below the agents are looked for; the supervisor itself follows the agents' processes.
const LOOK: Duration = Duration::from_secs(5);

/// How long a predecessor that let go of what only one may hold has to be gone.
const GOING: Duration = Duration::from_secs(5);

/// How far two reads of one process's start stay below, in microseconds: Linux tells it from the time of the boot, which
/// moves as the clock is set.
const DRIFT: u64 = if cfg!(target_os = "linux") { 2_000_000 } else { 1 };

/// A process known for good: its number and when it started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Known {
    pid: u32,
    started: u64,
}

impl Known {
    fn of(pid: u32) -> Option<Known> {
        let started = ide_core::system::start_time(pid)?;
        Some(Known { pid, started })
    }

    /// Whether `pid` is still the process that started at `started`.
    fn alive(self) -> bool {
        self.pid > 1 && ide_core::system::start_time(self.pid).is_some_and(|now| now.abs_diff(self.started) < DRIFT)
    }

    /// Whether it still runs, rather than only waits to be reaped.
    fn runs(self) -> bool {
        self.alive() && ide_core::system::status(self.pid).is_some_and(|status| !status.zombie)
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

struct Recorded {
    /// The leader of its group, whose number is the group's too.
    leader: Known,
    /// Whether it is an agent or a command of one, whose own children are looked for.
    agent: bool,
    /// The leaders of the groups below it, as the last look found them.
    below: Vec<Known>,
}

struct State {
    file: PathBuf,
    supervisor: WeakSupervisor,
    groups: BTreeMap<ProcessId, Recorded>,
    /// Whether the next look at the agents' groups is set.
    looking: bool,
    /// Whether a write of the file waits on the upkeep lane.
    scheduled: bool,
}

/// Ends, on a thread of its own, the groups that apps which used `folder` and are gone left running, then keeps the
/// groups `supervisor` starts for long-lived processes in a file of this app's in `folder`, until the subscription is
/// dropped. The folder comes from the caller, such as one in its data folder.
pub fn record(supervisor: &Supervisor, folder: &Path) -> Subscription {
    record_after(supervisor, folder, Duration::ZERO)
}

/// [`record`] for a process that is the only one to use `folder` at a time, as the lock it holds proves: one before it
/// that is still on its way out is waited for, so what it left is ended too.
pub fn record_alone(supervisor: &Supervisor, folder: &Path) -> Subscription {
    record_after(supervisor, folder, GOING)
}

fn record_after(supervisor: &Supervisor, folder: &Path, going: Duration) -> Subscription {
    let me = Known::of(std::process::id()).unwrap_or(Known {
        pid: std::process::id(),
        started: 0,
    });
    let (_, subscription) = recording(supervisor, folder.join(me.file_name()));
    let folder = folder.to_path_buf();
    ide_core::thread::detach_or_run("leftover-processes", move || {
        end_left_by_others(&folder, me, (going, GRACE));
    });
    subscription
}

/// Keeps the groups `supervisor` starts for long-lived processes in `file` until the subscription is dropped.
fn recording(supervisor: &Supervisor, file: PathBuf) -> (Arc<Mutex<State>>, Subscription) {
    let state = Arc::new(Mutex::new(State {
        file,
        supervisor: supervisor.downgrade(),
        groups: BTreeMap::new(),
        looking: false,
        scheduled: false,
    }));
    let heard = state.clone();
    let subscription = supervisor.subscribe(move |event| changed(&heard, event));
    (state, subscription)
}

/// Whether processes of `kind` live long enough, and outside a quit's reach after a crash, to be recorded.
fn long_lived(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Agent | Kind::AgentCommand | Kind::LanguageServer | Kind::Gate | Kind::DevServer | Kind::DebugAdapter
    )
}

fn changed(state: &Arc<Mutex<State>>, event: &Event) {
    let touched = match event {
        Event::Started(info) if long_lived(info.kind) && info.origin == Origin::Started => {
            let Some(leader) = Known::of(info.pid) else {
                return;
            };
            let agent = matches!(info.kind, Kind::Agent | Kind::AgentCommand);
            let recorded = Recorded {
                leader,
                agent,
                below: Vec::new(),
            };
            let look = {
                let mut locked = state.lock_ignoring_poison();
                locked.groups.insert(info.id, recorded);
                agent && !std::mem::replace(&mut locked.looking, true)
            };
            if look {
                look_later(state);
            }
            true
        }
        Event::Ended { id, .. } => state.lock_ignoring_poison().groups.remove(id).is_some(),
        Event::Started(_) => false,
    };
    if touched {
        schedule(state);
    }
}

/// Looks for the groups below the agents after [`LOOK`], and again as long as an agent runs and the record is kept.
fn look_later(state: &Arc<Mutex<State>>) {
    let weak = Arc::downgrade(state);
    ide_core::timer::after(LOOK, move || {
        let Some(state) = weak.upgrade() else { return };
        let queued = Arc::clone(&state);
        let looked = move || {
            if look(&queued) {
                look_later(&queued);
            }
        };
        if ide_core::lane::UPKEEP.try_run(looked).is_err() {
            look_later(&state);
        }
    });
}

/// Records the groups below the agents as they are now; whether an agent is left to look at again.
fn look(state: &Arc<Mutex<State>>) -> bool {
    let (supervisor, agents) = {
        let mut locked = state.lock_repairing("the record of processes", |_| {});
        let agents: Vec<(ProcessId, Known)> = (locked.groups.iter())
            .filter(|(_, recorded)| recorded.agent)
            .map(|(id, recorded)| (*id, recorded.leader))
            .collect();
        let supervisor = locked.supervisor.upgrade().filter(|_| !agents.is_empty());
        locked.looking = supervisor.is_some();
        let Some(supervisor) = supervisor else {
            return false;
        };
        (supervisor, agents)
    };
    let mut touched = false;
    for (id, leader) in agents {
        let found = leading(leader, &supervisor.descendants(id));
        let mut locked = state.lock_repairing("the record of processes", |_| {});
        if let Some(recorded) = locked.groups.get_mut(&id)
            && recorded.below != found
        {
            recorded.below = found;
            touched = true;
        }
    }
    if touched {
        schedule(state);
    }
    true
}

/// Those of `pids` that lead a group of their own and whose parents, all of `pids`, reach `root`, by their numbers.
fn leading(root: Known, pids: &[u32]) -> Vec<Known> {
    let seen: BTreeMap<u32, ide_core::system::Status> = (pids.iter())
        .filter_map(|pid| Some((*pid, ide_core::system::status(*pid)?)))
        .filter(|(_, status)| !status.zombie)
        .collect();
    let reaches = |pid: u32| {
        let mut at = pid;
        // A parent chain longer than the list would go in circles, as numbers handed out again meanwhile could.
        (0..=seen.len()).any(|_| {
            at = seen.get(&at).map_or(0, |status| status.parent);
            at == root.pid
        })
    };
    (seen.iter())
        .filter(|(pid, status)| status.group == **pid && reaches(**pid))
        .map(|(pid, status)| Known {
            pid: *pid,
            started: status.started,
        })
        .collect()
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
        let leaders =
            (locked.groups.values()).flat_map(|recorded| std::iter::once(&recorded.leader).chain(&recorded.below));
        (locked.file.clone(), format_leaders(leaders))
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
/// of apps that still run stay, after `going` for those on their way out.
fn end_left_by_others(folder: &Path, me: Known, (going, grace): (Duration, Duration)) {
    let Some(entries) = ide_core::diag::unless_missing("leftovers", folder, std::fs::read_dir(folder)) else {
        return;
    };
    let mut left = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(app) = name.to_str().and_then(Known::from_file_name) else {
            continue;
        };
        if app == me || !gone_within(app, going) {
            continue;
        }
        let path = entry.path();
        // A list that cannot be read stays, so a later start still ends what it names.
        let taken = std::fs::read(&path).and_then(|bytes| {
            left.extend(parse(&String::from_utf8_lossy(&bytes)));
            ide_core::atomic_write::remove(&path)
        });
        if let Err(error) = taken
            && error.kind() != std::io::ErrorKind::NotFound
        {
            ide_core::diag::report(
                "reading the processes left from an earlier run",
                format!("{}: {error}", path.display()),
            );
        }
    }
    end_left(&left, grace);
}

/// Whether `app` no longer runs, looked at until `going` passed.
fn gone_within(app: Known, going: Duration) -> bool {
    let until = std::time::Instant::now() + going;
    loop {
        if !app.runs() {
            return true;
        }
        if std::time::Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// `leader` with the leaders of the groups below it now, which the last look may have missed.
fn with_below(leader: Known) -> Vec<Known> {
    let Some(mut tree) = AgentTree::new(leader.pid) else {
        return vec![leader];
    };
    tree.refresh();
    let pids: Vec<u32> = tree.pids().filter_map(|pid| u32::try_from(pid).ok()).collect();
    let mut all = leading(leader, &pids);
    all.push(leader);
    all
}

/// Sends SIGTERM to each of `left` still led by its recorded leader, with the groups below it, and, after `grace`,
/// SIGKILL to those still there.
fn end_left(left: &[Known], grace: Duration) {
    let ours: std::collections::BTreeSet<i32> = left
        .iter()
        .filter(|leader| leader.alive())
        .flat_map(|leader| with_below(*leader))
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

    use super::*;

    fn eventually(what: &str, done: impl FnMut() -> bool) {
        ide_core::testing::eventually(Duration::from_secs(10), what, done);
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
            started: leader.started + 2 * DRIFT + 1,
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
            .args(["-c", "trap '' TERM; echo trapped; sleep 30"])
            .process_group(0)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(child.stdout.take().unwrap()), &mut said).unwrap();
        assert_eq!(said, "trapped\n");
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
        let unreadable = dir.join(Known { pid: 3, started: 1 }.file_name());
        std::fs::create_dir(&unreadable).unwrap();
        let me = Known {
            pid: std::process::id(),
            started: 0,
        };
        end_left_by_others(&dir, me, (Duration::ZERO, Duration::from_millis(100)));
        assert!(crashed_server.wait().unwrap().signal().is_some());
        assert!(!crashed_file.exists());
        assert!(
            unreadable.exists(),
            "a list that cannot be read stays for a later start"
        );
        assert!(
            its_server.try_wait().unwrap().is_none(),
            "the running app's server stays"
        );
        for child in [&mut running_app, &mut its_server] {
            child.kill().unwrap();
            child.wait().unwrap();
        }
    }

    /// A process that starts another in a group of its own, names it on its output and waits for it.
    fn with_a_group_below() -> Command {
        let mut command = Command::new("/usr/bin/perl");
        command
            .args([
                "-e",
                "my $p = fork(); if (!$p) { setpgrp(0, 0); print \"$$\\n\"; close(STDOUT); sleep(60); exit } waitpid($p, 0)",
            ])
            .stdout(std::process::Stdio::piped());
        command
    }

    /// The process [`with_a_group_below`] named on `output`.
    fn named(output: impl std::io::Read) -> Known {
        let mut line = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(output), &mut line).unwrap();
        Known::of(line.trim().parse().unwrap()).unwrap()
    }

    #[test]
    fn the_groups_an_agent_started_end_with_it() {
        let mut agent = with_a_group_below().process_group(0).spawn().unwrap();
        let below = named(agent.stdout.take().unwrap());
        assert!(below.runs());
        end_left(&[known(&agent)], Duration::from_millis(200));
        assert!(agent.wait().unwrap().signal().is_some());
        assert!(
            gone_within(below, Duration::from_secs(10)),
            "a group of its own below the agent ends too"
        );
    }

    #[test]
    fn the_groups_below_an_agent_are_recorded_beside_it() {
        let dir = ide_core::testing::scratch("leftovers-below");
        let supervisor = Supervisor::new();
        let (state, _record) = recording(&supervisor, dir.join("1-1"));
        let mut agent = supervisor.spawn(with_a_group_below(), Kind::Agent, "agent").unwrap();
        let below = named(agent.stdout.take().unwrap());
        assert!(supervisor.agent_has_work(agent.id), "looks at what the agent started");
        assert!(look(&state), "the agent runs, so it is looked at again");
        let found = state
            .lock()
            .unwrap()
            .groups
            .get(&agent.id)
            .map(|recorded| recorded.below.clone());
        assert_eq!(found, Some(vec![below]));
        supervisor.shutdown(Duration::from_millis(200));
        assert!(gone_within(below, Duration::from_secs(10)));
    }

    #[test]
    fn a_process_that_cut_itself_loose_from_the_agent_is_left_alone() {
        let mut child = sleeper();
        let me = Known::of(std::process::id()).unwrap();
        assert_eq!(leading(me, &[child.id()]), [known(&child)]);
        let elsewhere = Known { pid: 1, started: 0 };
        assert!(
            leading(elsewhere, &[child.id()]).is_empty(),
            "its parents do not lead to the agent any more"
        );
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn a_predecessor_on_its_way_out_is_waited_for() {
        let dir = ide_core::testing::scratch("leftovers-predecessor");
        let mut predecessor = sleeper();
        let mut its_agent = sleeper();
        let file = dir.join(known(&predecessor).file_name());
        std::fs::write(&file, format_leaders([known(&its_agent)].iter())).unwrap();
        let me = Known {
            pid: std::process::id(),
            started: 0,
        };
        let grace = Duration::from_millis(100);
        assert!(!gone_within(known(&predecessor), Duration::ZERO));
        predecessor.kill().unwrap();
        end_left_by_others(&dir, me, (Duration::from_secs(10), grace));
        assert!(its_agent.wait().unwrap().signal().is_some());
        assert!(!file.exists());
        predecessor.wait().unwrap();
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
