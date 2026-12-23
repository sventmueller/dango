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
#[cfg(test)]
mod tests;

use std::time::Duration;

use ide_net::Cancel;
use ide_process::tool::{Output, RunError};

use crate::discover::Adapters;
use crate::there::There;

pub use current::{current_program_there, prepare_there, processes_there, test_program_there};

/// How long a look at the server may take.
const LOOK_TIMEOUT: Duration = Duration::from_secs(30);

/// Runs `script` there without input; `line` hears its standard error line by line.
fn run(
    adapters: &Adapters,
    there: &dyn There,
    script: &str,
    timeout: Duration,
    cancel: Option<&Cancel>,
    line: &mut dyn FnMut(&str),
) -> Result<Output, RunError> {
    crate::there::run(
        adapters.supervisor(),
        adapters.env(),
        there,
        script,
        timeout,
        cancel,
        line,
    )
}
