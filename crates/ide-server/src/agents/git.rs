//! The git the iPhone's reads and restores of a session's checkpoints run, with the login shell's environment the
//! server captures once, as its sessions' git has it.

use std::sync::Mutex;

use ide_agent_host::checkpoints::GitSource;
use ide_core::LockIgnoringPoison;
use ide_git::Git;
use ide_process::Supervisor;

/// The login shell's environment, captured on the first worker thread that needs git.
#[derive(Default)]
pub(crate) struct LoginGit {
    env: Mutex<Option<Vec<(String, String)>>>,
}

impl LoginGit {
    /// The login shell's environment, captured on the first call.
    pub(crate) fn environment(&self) -> Vec<(String, String)> {
        let mut env = self.env.lock_ignoring_poison();
        super::editor_queries::login(&mut env).to_vec()
    }

    /// Takes `env` as the login shell's environment, for tests that point Claude's transcripts at a folder of theirs.
    #[cfg(test)]
    pub(crate) fn assume(&self, env: Vec<(String, String)>) {
        *self.env.lock_ignoring_poison() = Some(env);
    }
}

impl GitSource for LoginGit {
    fn git(&self) -> Option<Git> {
        let mut env = self.env.lock_ignoring_poison();
        let env = super::editor_queries::login(&mut env).to_vec();
        Some(Git::new(Supervisor::global(), env))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_git_takes_the_login_environment_captured_once() {
        let source = LoginGit::default();
        assert!(source.git().is_some());
        let captured = source.env.lock_ignoring_poison().clone();
        assert!(captured.as_ref().is_some_and(|env| !env.is_empty()));
        assert!(source.git().is_some());
        assert_eq!(*source.env.lock_ignoring_poison(), captured);
    }
}
