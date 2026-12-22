//! How the delayed sources run a program such as `docker` or `kubectl`, and the `PATH` they look for it in: the app
//! installs its way, as Dango does with its supervisor and the login shell's environment (E10, E23). Until it does,
//! these sources find nothing, as a program started straight from this process would get the GUI's environment.

use std::ffi::OsString;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

/// The app's way of running the programs the suggestions ask.
pub trait Programs: Send + Sync {
    /// The `PATH` the programs are looked up in.
    fn path(&self) -> Option<OsString>;
    /// What `program` with `args` printed, run in `folder`, if it ended well by `deadline`; it is ended then.
    fn output(&self, program: &Path, args: &[&str], folder: &Path, deadline: Instant) -> Option<String>;
}

static PROGRAMS: OnceLock<&'static dyn Programs> = OnceLock::new();

/// Runs the suggestions' programs through `programs` from now on; the first installation wins.
pub fn install_programs(programs: &'static dyn Programs) {
    let _ = PROGRAMS.set(programs);
}

/// The installed way, if the app installed one.
pub(crate) fn programs() -> Option<&'static dyn Programs> {
    PROGRAMS.get().copied().or(UNINSTALLED)
}

#[cfg(not(test))]
const UNINSTALLED: Option<&'static dyn Programs> = None;
#[cfg(test)]
const UNINSTALLED: Option<&'static dyn Programs> = Some(&tests::Direct);

#[cfg(test)]
pub(crate) mod tests {
    use std::ffi::OsString;
    use std::io::Read;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    use super::Programs;

    /// Programs started by the test process with its own `PATH`.
    pub(crate) struct Direct;

    impl Programs for Direct {
        fn path(&self) -> Option<OsString> {
            std::env::var_os("PATH")
        }

        fn output(&self, program: &Path, args: &[&str], folder: &Path, deadline: Instant) -> Option<String> {
            let mut child = Command::new(program)
                .args(args)
                .current_dir(folder)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            let mut stdout = child.stdout.take()?;
            let reader = std::thread::spawn(move || {
                let mut out = String::new();
                let _ = stdout.read_to_string(&mut out);
                out
            });
            loop {
                match child.try_wait() {
                    Ok(Some(status)) if status.success() => break,
                    Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return None;
                    }
                }
            }
            reader.join().ok()
        }
    }
}
