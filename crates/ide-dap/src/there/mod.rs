//! The server of a remote workspace as every part of the debugger reaches it (E216): its clients of the master
//! connection, the scripts that run there and the paths that cross between there and the copy here. What the debugger
//! does with it, finding adapters and building programs there, is in `remote`.

pub(crate) mod paths;
pub(crate) mod scripts;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use ide_net::Cancel;
use ide_process::Supervisor;
use ide_process::tool::{Helper, Output, RunError};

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

/// Runs `script` there without input; `line` hears its standard error line by line.
pub(crate) fn run(
    supervisor: &Supervisor,
    env: &[(String, String)],
    there: &dyn There,
    script: &str,
    timeout: Duration,
    cancel: Option<&Cancel>,
    line: &mut dyn FnMut(&str),
) -> Result<Output, RunError> {
    let command = there.shell(script);
    let mut all = env.to_vec();
    all.extend(command.get_envs().filter_map(|(name, value)| {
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
        supervisor,
        env: &all,
        timeout,
        cancel,
    };
    let home = ide_process::tool::var(env, "HOME").map_or_else(ide_core::paths::home, PathBuf::from);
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
