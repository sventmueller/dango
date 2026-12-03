//! The self-test's hooks of `work.rs`.

use std::sync::atomic::{AtomicBool, Ordering};

static ISOLATED: AtomicBool = AtomicBool::new(false);

/// Keeps the user's own git configuration, such as signing or hooks paths, out of the git the panels start from now
/// on, as `IDE_SELFTEST` in the environment does too; the self-test calls it before the first workspace opens.
pub fn isolate_git_config() {
    ISOLATED.store(true, Ordering::Relaxed);
}

pub(crate) fn for_selftest(mut environment: Vec<(String, String)>) -> Vec<(String, String)> {
    if ISOLATED.load(Ordering::Relaxed) || std::env::var_os("IDE_SELFTEST").is_some() {
        environment.push(("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()));
        environment.push(("GIT_CONFIG_NOSYSTEM".into(), "1".into()));
    }
    environment
}
