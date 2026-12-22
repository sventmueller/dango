//! Debugging in a remote workspace (E216): the panel, the breakpoints and the editors stay on this Mac, the adapter
//! and the program run on the server. The adapter speaks over the standard streams of an ssh client of the
//! workspace's master connection; one that only listens gets a Unix socket in a private folder there, reached with
//! `ssh -W` through the same master, so no port opens on either machine. Paths cross in both directions: what the
//! session sends names the files there, what the adapter sends names the files of the copy (`paths`).
//!
//! Nothing runs there before the user let the workspace run programs on its server (E209), and nothing of the
//! project runs on this Mac (E215): a build, the adapter and the program run there, found in the login shell's `PATH`
//! there and in a tools folder there, which holds what the app puts there itself, such as js-debug.

mod current;
mod find;
pub(crate) mod paths;
pub(crate) mod scripts;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use ide_net::Cancel;
use ide_process::tool::{Helper, Output, RunError};

use crate::discover::Adapters;

pub use current::{current_program_there, prepare_there, processes_there, test_program_there};

/// A remote workspace's server as the debugger reaches it; the app makes one of the workspace's connection and copy.
pub trait There: Send + Sync {
    /// The path there that `path` of the copy stands for; `None` outside the copy.
    fn there(&self, path: &Path) -> Option<PathBuf>;
    /// The path of the copy that stands for `path` there; `None` outside the folder there.
    fn here(&self, path: &Path) -> Option<PathBuf>;
    /// A client of the master connection that runs `script` in `/bin/sh` there, its three pipes ready for the caller.
    fn shell(&self, script: &str) -> Command;
    /// A client of the master connection whose standard input and output are a connection to the Unix socket
    /// `socket` there.
    fn dial(&self, socket: &str) -> Command;
    /// The tools folder there, as a shell word; `None` takes the cache folder of the user there. A folder given here
    /// also holds what Go, Delve and the other programs write for themselves (`state` in it), so that a run leaves
    /// nothing elsewhere, as on a machine kept for tests (E218).
    fn tools(&self) -> Option<String> {
        None
    }
}

/// How long a look at the server may take.
const LOOK_TIMEOUT: Duration = Duration::from_secs(30);

/// Runs `script` there without input; `line` hears its standard error line by line.
pub(crate) fn run(
    adapters: &Adapters,
    there: &dyn There,
    script: &str,
    timeout: Duration,
    cancel: Option<&Cancel>,
    line: &mut dyn FnMut(&str),
) -> Result<Output, RunError> {
    let command = there.shell(script);
    let mut env = adapters.env().to_vec();
    env.extend(command.get_envs().filter_map(|(name, value)| {
        Some((
            name.to_string_lossy().into_owned(),
            value?.to_string_lossy().into_owned(),
        ))
    }));
    let args: Vec<String> = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let helper = Helper {
        supervisor: adapters.supervisor(),
        env: &env,
        timeout,
        cancel,
    };
    let home = ide_process::tool::var(adapters.env(), "HOME").map_or_else(ide_core::paths::home, PathBuf::from);
    helper.run(Path::new(command.get_program()), &args, &home, line)
}

/// The values a script printed as `name=value` lines.
pub(crate) fn values(output: &str) -> Vec<(String, String)> {
    output
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(name, value)| (name.trim().to_string(), value.trim().to_string()))
        .collect()
}

/// The value of `name` among `values`, unless it is empty.
pub(crate) fn value<'a>(values: &'a [(String, String)], name: &str) -> Option<&'a str> {
    values
        .iter()
        .rev()
        .find(|(n, v)| n == name && !v.is_empty())
        .map(|(_, v)| v.as_str())
}
