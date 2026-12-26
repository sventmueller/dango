//! Gate and setup commands of orders (E187, C67, C68, F53): `/bin/sh -c` in the order's worktree under the gate profile
//! of `sandbox-exec` (bubblewrap under Linux), through the supervisor as `Kind::Gate`, with an environment without
//! credentials (E186), the run's own temporary folder and private git folder (`ide_git::GateGitDir`), a deadline and an
//! output limit; what the command printed is cut to its end for the builder and the evidence (I8), the tests it ran are
//! counted where its tool's summary can be read, and whatever it left in the worktree fails it. Everything here blocks.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ide_factory::gates::{CommandOutcome, TestCount};
use ide_factory::workflow::GateSandbox;
use ide_process::Supervisor;
use ide_process::gate::{Gate, Limits, Stopped};
use ide_process::sandbox::{Network, Profile};
use ide_process::supervisor::Ending;

use super::clean_output::{excerpt, without_secrets};
use super::job::Job;
use super::not_run::NotRun;
use super::test_services;

/// The variable that names the folder of a gate's pictures for the evidence.
pub(super) const IMAGES_VARIABLE: &str = "GATE_IMAGES_DIR";

/// Runs `job` until it ended and nothing of its process group is left, and says what it did, or why it could not run or
/// be judged: then the command neither passed nor failed.
pub(super) fn run(job: &Job, git: Option<&ide_git::Repository>) -> Result<CommandOutcome, NotRun> {
    if let Some(images) = &job.images {
        std::fs::create_dir_all(images)?;
    }
    let started = Instant::now();
    let deadline = Duration::from_millis(job.run.deadline_ms);
    let services = match test_services::start(job, started + deadline) {
        Ok(services) => services,
        Err(why) => {
            return Ok(CommandOutcome {
                services_failed: true,
                excerpt: why.0,
                ..CommandOutcome::default()
            });
        }
    };
    // The private copy's `GIT_DIR` would lead a test suite's own repositories into it, so only a configuration that
    // may hold credentials gets one; without a sandbox git reads everything itself.
    let sandboxed = job.run.sandbox != GateSandbox::Off;
    let hidden_config = sandboxed && git.is_none_or(ide_git::GateGitDir::needed);
    // Without its private git folder git inside the gate fails, as the shared one's configuration is unreadable there.
    let private = git
        .filter(|_| hidden_config)
        .map(|repo| ide_git::GateGitDir::build(repo, &job.folder.join("git")))
        .transpose()?;
    let temp = short_temp()?;
    let neutral = if sandboxed && private.is_none() {
        ide_git::GateGitDir::neutral_environment(&temp.join("git"))
    } else {
        Ok(Vec::new())
    };
    let neutral = neutral.inspect_err(|_| remove_temp(&temp))?;
    let profile = profile(job, &temp, private.as_ref(), hidden_config).ports(&services.ports());
    let mut env = environment(job, &temp, private.as_ref(), neutral);
    env.retain(|(name, _)| !services.variables().iter().any(|(set, _)| set == name));
    env.extend(services.variables());
    let gate = Gate {
        supervisor: Supervisor::global(),
        env: &env,
        sandbox: (job.run.sandbox != GateSandbox::Off).then_some(&profile),
        limits: Limits {
            deadline: deadline.saturating_sub(started.elapsed()),
            output: job.run.output_limit,
            ..Limits::default()
        },
        cancel: Some(&job.cancel),
    };
    let ran = gate.run(
        Path::new("/bin/sh"),
        &["-c", &job.run.command],
        &job.worktree,
        &job.label,
    );
    remove_temp(&temp);
    if let Some(Err(error)) = private.map(ide_git::GateGitDir::remove) {
        ide_core::diag::report("removing a gate's private git folder", error);
    }
    let outcome = ran?;
    let left_behind = git.map(left_behind).transpose()?.unwrap_or_default();
    let output = format!("{}{}", outcome.stdout, outcome.stderr);
    Ok(CommandOutcome {
        exit: match outcome.ending {
            Ending::Code(code) if outcome.stopped.is_none() => Some(code),
            _ => None,
        },
        timed_out: outcome.stopped == Some(Stopped::Deadline),
        output_cut: outcome.stopped == Some(Stopped::Output),
        tests: count_tests(&output),
        left_behind,
        duration_ms: u64::try_from(outcome.took.as_millis()).unwrap_or(u64::MAX),
        excerpt: without_secrets(excerpt(&output), &job.env, &job.rules),
        images: job.images.as_deref().map(pictures).unwrap_or_default(),
        services_failed: false,
    })
}

fn remove_temp(temp: &Path) {
    ide_core::diag::unless_missing(
        "removing a gate's temporary folder",
        temp,
        std::fs::remove_dir_all(temp),
    );
}

/// The gate profile for `job` with its temporary folder `temp`: writing in the worktree, the pictures' folder and the
/// private git folder; reading the path dependencies and the shared git folder except its records of remotes, and its
/// configuration when `hidden_config`; local ports and pseudo-terminals when the project relaxed it.
fn profile(job: &Job, temp: &Path, private: Option<&ide_git::GateGitDir>, hidden_config: bool) -> Profile {
    let mut writable = vec![job.worktree.clone()];
    writable.extend(job.images.iter().cloned());
    writable.extend(private.map(|private| private.folder().to_path_buf()));
    let mut readable = job.dependencies.clone();
    readable.extend(job.common_dir.iter().cloned());
    let mut profile = Profile::gate(&writable, temp, &ide_core::paths::home())
        .readable(&readable)
        .links(&job.links)
        .unreadable(&remote_records(job.common_dir.as_deref(), hidden_config));
    if !job.run.network.is_empty() {
        profile = profile.network(Network::On);
    }
    let sockets: Vec<PathBuf> = job.run.sockets.iter().map(PathBuf::from).collect();
    profile = profile.sockets(&sockets);
    if job.run.sandbox == GateSandbox::Relaxed {
        profile = profile.loopback().terminals();
    }
    let path = job.env.iter().find(|(name, _)| name == "PATH");
    if let Some(launcher) = ide_process::sandbox::launcher(path.map(|(_, value)| std::ffi::OsStr::new(value))) {
        profile = profile.launcher(&launcher);
    }
    profile
}

/// A new folder for a run's temporary files below [`SHARED_TEMP`], which no other user may enter. Below the run folder
/// in Application Support, the path of a Unix socket a test makes there passes the 104 bytes macOS allows.
/// The system's temporary folder, resolved, as the sandbox compares resolved paths.
const SHARED_TEMP: &str = if cfg!(target_vendor = "apple") {
    "/private/tmp"
} else {
    "/tmp"
};

fn short_temp() -> std::io::Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.subsec_nanos());
    let mut last = std::io::Error::other("no free name");
    for attempt in 0..16u32 {
        let path = Path::new(SHARED_TEMP).join(format!("gate-{}-{nanos:x}-{attempt}", std::process::id()));
        match std::fs::DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => last = error,
            Err(error) => return Err(error),
        }
    }
    Err(last)
}

/// The environment without credentials with the run's own variables, then the temporary folder `temp`, the pictures'
/// folder and the variables that point git at the private git folder or, without one, the `neutral` ones, which the
/// run's variables cannot replace.
fn environment(
    job: &Job,
    temp: &Path,
    private: Option<&ide_git::GateGitDir>,
    neutral: Vec<(String, String)>,
) -> Vec<(String, String)> {
    let mut env = job.env.clone();
    env.extend(job.run.env.iter().map(|(k, v)| (k.clone(), v.clone())));
    let mut own = vec![
        ("TMPDIR".to_string(), temp.to_string_lossy().into_owned()),
        // xcrun keeps its tool cache under the user's temp folder, which the gate cannot write; without its own
        // cache every call of Apple's git, cc or ld through xcrun costs about a second.
        (
            "xcrun_db".to_string(),
            temp.join("xcrun_db").to_string_lossy().into_owned(),
        ),
        // Go fails without a build cache it can write, and its default lies in the home folder, which a gate only reads.
        (
            "GOCACHE".to_string(),
            temp.join("go-build").to_string_lossy().into_owned(),
        ),
    ];
    if let Some(images) = &job.images {
        own.push((IMAGES_VARIABLE.into(), images.to_string_lossy().into_owned()));
    }
    own.extend(private.map_or(neutral, ide_git::GateGitDir::environment));
    env.retain(|(name, _)| !own.iter().any(|(set, _)| set == name));
    env.extend(own);
    env
}

/// The files of the shared git folder `common_dir` that can hold a remote's address with its token: the record of the
/// last fetch and the reflogs, whose entry for the clone names where it came from, and with `config` the
/// configuration.
fn remote_records(common_dir: Option<&Path>, config: bool) -> Vec<PathBuf> {
    let names: &[&str] = if config {
        &["config", "FETCH_HEAD", "logs"]
    } else {
        &["FETCH_HEAD", "logs"]
    };
    common_dir
        .map(|dir| names.iter().map(|name| dir.join(name)).collect())
        .unwrap_or_default()
}

/// What `git status` shows in the worktree after a gate, untracked files included and ignored ones not, or why nobody
/// can tell.
pub(super) fn left_behind(copy: &ide_git::Repository) -> Result<Vec<String>, NotRun> {
    let options = ide_git::StatusOptions {
        untracked: ide_git::Untracked::All,
        ignored: false,
    };
    let status = copy.status(options)?;
    Ok(status
        .entries
        .into_iter()
        .filter(|entry| entry.kind != ide_git::EntryKind::Ignored)
        .map(|entry| entry.path.to_string_lossy().into_owned())
        .collect())
}

/// The folder for a gate's pictures as the workflow file names it, a leading `~/` standing for `home`.
pub(super) fn images_folder(images: &str, home: &Path) -> PathBuf {
    match images.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(images),
    }
}

fn pictures(folder: &Path) -> Vec<String> {
    let listed = std::fs::read_dir(folder).and_then(|entries| {
        let paths = entries.map(|entry| entry.map(|e| e.path()));
        paths.collect::<std::io::Result<Vec<PathBuf>>>()
    });
    let mut found: Vec<String> = listed
        .unwrap_or_else(|error| {
            ide_core::diag::report("reading a gate's pictures", error);
            Vec::new()
        })
        .into_iter()
        .filter(|path| {
            path.extension()
                .is_some_and(|x| ["png", "jpg", "jpeg", "gif", "pdf", "svg"].contains(&&*x.to_string_lossy()))
        })
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    found.sort();
    found
}

/// The numbers before the words of `words` in `line`, such as `5 passed`, summed per word.
fn numbers(line: &str, words: &[&str]) -> Vec<u32> {
    let tokens: Vec<&str> = line
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';' || c == '(' || c == ')')
        .filter(|t| !t.is_empty())
        .collect();
    words
        .iter()
        .map(|word| {
            tokens
                .windows(2)
                .filter(|pair| pair[1].trim_end_matches('.') == *word)
                .filter_map(|pair| pair[0].parse::<u32>().ok())
                .sum()
        })
        .collect()
}

/// How many tests ran, failed and were skipped, from the summaries of libtest, nextest, pytest, Jest and Vitest;
/// `None` when the output has none, as for a command whose tool cannot be told.
pub(super) fn count_tests(output: &str) -> Option<TestCount> {
    let mut count = TestCount::default();
    let mut seen = false;
    for line in output.lines().map(str::trim) {
        let summary = line.starts_with("test result:")
            || (line.starts_with("Summary [") && line.contains("tests run"))
            || (line.starts_with('=') && line.ends_with('=') && line.contains(" in "))
            || line.starts_with("Tests:")
            || (line.starts_with("Tests ") && line.contains("passed"));
        if !summary {
            continue;
        }
        seen = true;
        let found = numbers(line, &["passed", "failed", "ignored", "skipped", "todo"]);
        count.ran += found[0] + found[1];
        count.failed += found[1];
        count.skipped += found[2] + found[3] + found[4];
    }
    seen.then_some(count)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_runs_temporary_folder_is_short_new_and_closed_to_other_users() {
        use std::os::unix::fs::PermissionsExt;
        let (first, second) = (super::short_temp().unwrap(), super::short_temp().unwrap());
        assert_ne!(first, second);
        assert!(first.as_os_str().len() < 48, "{first:?}");
        let mode = std::fs::metadata(&first).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        for folder in [first, second] {
            std::fs::remove_dir(folder).unwrap();
        }
    }

    use super::*;

    #[test]
    fn a_pictures_folder_under_the_home_folder_is_expanded() {
        let home = Path::new("/Users/me");
        assert_eq!(
            images_folder("~/gate-pictures/o1/5", home),
            PathBuf::from("/Users/me/gate-pictures/o1/5")
        );
        assert_eq!(images_folder("/tmp/pictures", home), PathBuf::from("/tmp/pictures"));
    }

    #[test]
    fn the_summaries_of_the_usual_tools_are_counted() {
        let cargo = "running 3 tests\ntest result: ok. 3 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out\n\
                     test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n";
        assert_eq!(
            count_tests(cargo),
            Some(TestCount {
                ran: 3,
                failed: 0,
                skipped: 1
            })
        );
        let nextest = "     Summary [   1.2s] 10 tests run: 9 passed, 1 failed, 2 skipped\n";
        assert_eq!(
            count_tests(nextest).map(|c| (c.ran, c.failed, c.skipped)),
            Some((10, 1, 2))
        );
        let pytest = "===== 4 passed, 1 skipped in 0.12s =====\n";
        assert_eq!(count_tests(pytest).map(|c| (c.ran, c.skipped)), Some((4, 1)));
        let jest = "Tests:       1 failed, 5 passed, 6 total\n";
        assert_eq!(count_tests(jest).map(|c| (c.ran, c.failed)), Some((6, 1)));
        assert_eq!(count_tests("make: Nothing to be done\n"), None);
        let none = "test result: ok. 0 passed; 0 failed; 3 ignored; 0 measured\n";
        assert_eq!(
            count_tests(none).map(|c| c.ran),
            Some(0),
            "only ignored tests count as none run"
        );
    }

    #[test]
    fn the_shared_git_folders_records_of_remotes_stay_unreadable() {
        assert_eq!(
            remote_records(Some(Path::new("/r/.git")), true),
            ["/r/.git/config", "/r/.git/FETCH_HEAD", "/r/.git/logs"].map(PathBuf::from)
        );
        assert_eq!(
            remote_records(Some(Path::new("/r/.git")), false),
            ["/r/.git/FETCH_HEAD", "/r/.git/logs"].map(PathBuf::from)
        );
        assert!(remote_records(None, true).is_empty());
    }
}
