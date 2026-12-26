//! The git the iPhone's reads and restores of a session's checkpoints run, with the login shell's environment the
//! server captures once, as its sessions' git has it.

use ide_agent_host::checkpoints::GitSource;
use ide_git::Git;
use ide_process::Supervisor;
use ide_process::login_env::{LoginEnv, Variables};

/// The login shell's environment, captured on the first worker thread that needs it.
#[derive(Default)]
pub(crate) struct LoginGit(LoginEnv);

impl LoginGit {
    pub(crate) fn environment(&self) -> Variables {
        self.0.get()
    }

    /// Takes `env` as the login shell's environment, for tests that point Claude's transcripts at a folder of theirs.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn assume(&self, env: Vec<(String, String)>) {
        self.0.assume(env);
    }
}

impl GitSource for LoginGit {
    fn git(&self) -> Option<Git> {
        Some(Git::new(Supervisor::global(), self.environment().to_vec()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_git_takes_the_login_environment_captured_once() {
        let source = LoginGit::default();
        assert!(source.git().is_some());
        let captured = source.environment();
        assert!(!captured.is_empty());
        assert!(std::sync::Arc::ptr_eq(&captured, &source.environment()));
    }
}
