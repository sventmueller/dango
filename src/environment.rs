//! The environment processes get: the user's login shell's, read once in the background at launch, and for a process
//! in a trusted project folder of this Mac what its direnv or mise files add (E376).

use ide_core::{IgnoringPoison, LockIgnoringPoison};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, LazyLock, Mutex, OnceLock};
use std::time::Duration;

use ide_process::Supervisor;
use ide_process::project_env::{self, Resolver};
use ide_process::shell_env::{self, CaptureError};

/// How long a slow shell startup may take before the app falls back to its own environment.
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(10);

/// Where launchd's PATH lacks the usual places for developer tools on a Mac.
const FALLBACK_PATHS: [&str; 6] = [
    "/opt/homebrew/bin",
    "/opt/homebrew/sbin",
    "/usr/local/bin",
    "/usr/bin",
    "/bin",
    "/usr/sbin",
];

/// How long `direnv export` or `mise env` may take before a process starts without what they add.
pub(crate) const PROJECT_TIMEOUT: Duration = Duration::from_secs(10);

static ENVIRONMENT: OnceLock<Vec<(String, String)>> = OnceLock::new();
static READY: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());
static PROJECTS: LazyLock<project_env::Cache> = LazyLock::new(project_env::Cache::new);

/// Reads the login shell's environment on a thread of its own.
pub(crate) fn start() {
    let started = crate::util::spawn("login-env", || {
        let home = ide_core::paths::home();
        let environment =
            match shell_env::capture(Supervisor::global(), &shell_env::user_shell(), &home, CAPTURE_TIMEOUT) {
                Ok(environment) => environment,
                Err(error) => {
                    crate::diag::report("login shell environment", describe(&error));
                    fallback()
                }
            };
        publish(environment);
    });
    if let Err(why) = started {
        crate::diag::report("login shell environment", why);
        publish(fallback());
    }
}

fn publish(environment: Vec<(String, String)>) {
    let _ = ENVIRONMENT.set(environment);
    let (lock, ready) = &READY;
    *lock.lock_ignoring_poison() = true;
    ready.notify_all();
}

/// The environment, once it is known.
pub(crate) fn get() -> Option<&'static [(String, String)]> {
    ENVIRONMENT.get().map(Vec::as_slice)
}

/// The environment, waiting up to `timeout` for it.
pub(crate) fn wait(timeout: Duration) -> Option<&'static [(String, String)]> {
    if let Some(environment) = get() {
        return Some(environment);
    }
    ide_core::main_guard::blocking("the login shell's environment");
    let (lock, ready) = &READY;
    let guard = lock.lock_ignoring_poison();
    let _ = ready
        .wait_timeout_while(guard, timeout, |done| !*done)
        .ignoring_poison();
    get()
}

/// The environment of a process working in `folder`, waiting up to `limit` for the login shell's; runs direnv or mise
/// when the folder's files changed since they last ran, so only off the main thread. `None` once `cancel` is, which
/// stops them, as when what asked for the environment went away.
pub(crate) fn in_folder_until(
    folder: &Path,
    limit: Duration,
    cancel: Option<&ide_core::Cancel>,
) -> Option<Vec<(String, String)>> {
    let base = wait(limit)?;
    let Some(config) = project_folder(folder) else {
        return Some(base.to_vec());
    };
    ide_core::main_guard::blocking("a project's direnv or mise environment");
    let resolver = Resolver {
        supervisor: Supervisor::global(),
        env: base,
        deadline: PROJECT_TIMEOUT,
        cancel,
    };
    let (overlay, problems) = PROJECTS.resolve(&resolver, &config);
    if cancel.is_some_and(ide_core::Cancel::is_cancelled) {
        return None;
    }
    for problem in problems {
        crate::diag::report("project environment", format!("{}: {problem}", config.display()));
    }
    Some(overlay.apply(base))
}

/// `in_folder_until` without running anything: `None` while the login shell's environment is unknown or the folder's
/// direnv or mise files have not been evaluated since they changed.
pub(crate) fn known_in(folder: &Path) -> Option<Vec<(String, String)>> {
    let base = get()?;
    match project_folder(folder) {
        None => Some(base.to_vec()),
        Some(config) => PROJECTS.current(&config, base).map(|overlay| overlay.apply(base)),
    }
}

/// The folder whose direnv or mise files apply to `folder`, if the app may evaluate them: one below the home folder
/// that the user trusts, never a remote workspace's copy (E22, E207).
fn project_folder(folder: &Path) -> Option<PathBuf> {
    ide_core::main_guard::blocking("which direnv or mise files apply to a folder");
    if ide_remote::registry::bin_for(folder).is_some() {
        return None;
    }
    let home = ide_core::paths::home();
    let top = if folder.starts_with(&home) {
        home.as_path()
    } else {
        Path::new("/")
    };
    project_env::config_folder(folder, top)
        .filter(|found| found != top)
        .filter(|found| crate::trust::is_trusted_on_disk(found))
}

fn describe(error: &CaptureError) -> String {
    match error {
        CaptureError::Start(e) => format!("could not start the shell: {e}"),
        CaptureError::Timeout => "the shell did not finish in time".into(),
        CaptureError::NoEnvironment => "the shell printed no environment".into(),
    }
}

/// The app's own environment with the usual tool folders on its PATH.
fn fallback() -> Vec<(String, String)> {
    let mut environment: Vec<(String, String)> = std::env::vars().filter(|(name, _)| name != "PATH").collect();
    let home = ide_core::paths::home();
    let mut path: Vec<String> = [".cargo/bin", ".local/bin", "go/bin"]
        .iter()
        .map(|dir| home.join(dir).to_string_lossy().into_owned())
        .collect();
    path.extend(FALLBACK_PATHS.iter().map(ToString::to_string));
    environment.push(("PATH".into(), path.join(":")));
    environment
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_capture_failure_is_worded_for_the_log() {
        let start = describe(&CaptureError::Start(std::io::Error::other("no such shell")));
        assert_eq!(start, "could not start the shell: no such shell");
        assert_eq!(describe(&CaptureError::Timeout), "the shell did not finish in time");
        assert_eq!(
            describe(&CaptureError::NoEnvironment),
            "the shell printed no environment"
        );
    }

    #[test]
    fn the_fallback_has_one_path_with_the_home_tool_folders_first_and_the_usual_places_after() {
        let environment = fallback();
        let paths: Vec<&str> = environment
            .iter()
            .filter(|(name, _)| name == "PATH")
            .map(|(_, value)| value.as_str())
            .collect();
        let [path] = paths.as_slice() else {
            panic!("one PATH expected, got {paths:?}");
        };
        let entries: Vec<&str> = path.split(':').collect();
        let home = ide_core::paths::home();
        let tools: Vec<String> = [".cargo/bin", ".local/bin", "go/bin"]
            .iter()
            .map(|dir| home.join(dir).to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries[..3], tools.iter().map(String::as_str).collect::<Vec<_>>()[..]);
        assert_eq!(entries[3..], FALLBACK_PATHS[..]);
        let others = std::env::vars().filter(|(name, _)| name != "PATH").count();
        assert_eq!(environment.len(), others + 1);
    }
}
