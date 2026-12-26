//! The login shell's environment for a process that runs for long, such as the server: read once, and read again later
//! where the shell failed, so that one slow start of the shell does not cost every later child its `PATH`.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_core::LockRepairing;

use crate::shell_env::{CaptureError, capture, user_shell};
use crate::supervisor::Supervisor;

/// How long the shell may take before the process's own environment stands in.
const PATIENCE: Duration = Duration::from_secs(10);

/// How long the process's own environment stands in before the shell is asked again.
const PAUSE: Duration = Duration::from_secs(60);

/// What the diagnostics call what is known of the environment.
const KNOWN: &str = "the login shell's environment";

pub type Variables = Arc<[(String, String)]>;

#[derive(Default)]
enum Known {
    #[default]
    Nothing,
    Read(Variables),
    /// The shell failed then, and this process's own environment stands in.
    Failed(Instant, Variables),
}

/// The login shell's environment, read on the first call.
#[derive(Default)]
pub struct LoginEnv(Mutex<Known>);

impl LoginEnv {
    /// The login shell's environment; while the shell fails, which the log says, this process's own.
    pub fn get(&self) -> Variables {
        self.get_with(Instant::now(), || {
            capture(Supervisor::global(), &user_shell(), &ide_core::paths::home(), PATIENCE)
        })
    }

    /// `get` at `now`, with `read` as the shell; callers that come meanwhile wait for it.
    pub fn get_with(
        &self,
        now: Instant,
        read: impl FnOnce() -> Result<Vec<(String, String)>, CaptureError>,
    ) -> Variables {
        let mut known = self.0.lock_or_reset(KNOWN);
        match &*known {
            Known::Read(variables) => return Arc::clone(variables),
            Known::Failed(at, own) if now.saturating_duration_since(*at) < PAUSE => return Arc::clone(own),
            Known::Nothing | Known::Failed(..) => {}
        }
        match read() {
            Ok(variables) => {
                let variables = Variables::from(variables);
                *known = Known::Read(Arc::clone(&variables));
                variables
            }
            Err(error) => {
                ide_core::diag::report("reading the login shell's environment", format!("{error:?}"));
                let own: Variables = std::env::vars().collect();
                *known = Known::Failed(now, Arc::clone(&own));
                own
            }
        }
    }

    /// Takes `variables` as the login shell's environment from now on.
    pub fn assume(&self, variables: Vec<(String, String)>) {
        *self.0.lock_or_reset(KNOWN) = Known::Read(variables.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell() -> Vec<(String, String)> {
        vec![("PATH".to_owned(), "/opt/tools".to_owned())]
    }

    #[test]
    fn a_shell_that_failed_once_is_asked_again_after_a_pause_and_then_kept() {
        let env = LoginEnv::default();
        let start = Instant::now();
        let own = env.get_with(start, || Err(CaptureError::Timeout));
        assert_eq!(own.len(), std::env::vars().count());
        let soon = env.get_with(start + PAUSE / 2, || panic!("asked again too soon"));
        assert_eq!(soon, own);
        assert_eq!(*env.get_with(start + PAUSE, || Ok(shell())), *shell());
        assert_eq!(*env.get_with(start + PAUSE * 9, || panic!("read already")), *shell());
    }

    #[test]
    fn an_environment_taken_for_the_shells_asks_no_shell() {
        let env = LoginEnv::default();
        env.assume(shell());
        assert_eq!(*env.get(), *shell());
    }
}
