//! The programs the terminal's suggestions ask, such as `docker ps`, in the app's supervisor (E10, E23): from the login
//! shell's `PATH` with its environment and within their deadline. The shells themselves go to the supervisor as the
//! `ide_core::Spawner` it is.

use std::ffi::OsString;
use std::path::Path;
use std::time::Instant;

use ide_process::Supervisor;
use ide_process::tool::Helper;

/// The programs of the suggestions, run as the app runs its helpers.
pub(crate) struct Programs;

impl term_suggest::Programs for Programs {
    fn path(&self) -> Option<OsString> {
        ide_process::tool::var(crate::environment::get()?, "PATH").map(OsString::from)
    }

    fn output(&self, program: &Path, args: &[&str], folder: &Path, deadline: Instant) -> Option<String> {
        let helper = Helper {
            supervisor: Supervisor::global(),
            env: crate::environment::get()?,
            timeout: deadline.saturating_duration_since(Instant::now()),
            cancel: None,
        };
        let output = helper.run(program, args, folder, &mut |_| {}).ok()?;
        output.succeeded().then_some(output.stdout)
    }
}
