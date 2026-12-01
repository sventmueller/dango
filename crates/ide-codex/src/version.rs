//! Which Codex is installed: `codex --version`, and whether this build was tested against it (E147). An older one
//! gets the ACP adapter instead.

use std::path::Path;

use ide_process::Supervisor;

use crate::session::SessionError;
pub use ide_agent_core::Version;

/// The oldest release the protocol here was taken from and tested against (`docs/codex.md`).
pub const TESTED: Version = Version {
    major: 0,
    minor: 167,
    patch: 0,
};

/// `found` when this build speaks its protocol, else why not.
pub fn check(found: Option<Version>) -> Result<Version, SessionError> {
    match found {
        Some(version) if version >= TESTED => Ok(version),
        found => Err(SessionError::Unsupported { found, tested: TESTED }),
    }
}

/// Runs `program --version` with the environment `env` through `supervisor` and checks the release it names; this
/// waits for the process, so it runs off the main thread.
pub fn probe(supervisor: &Supervisor, program: &Path, env: &[(String, String)]) -> Result<Version, SessionError> {
    check(ide_agent_core::version::probe(
        supervisor,
        program,
        env,
        "codex --version",
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_older_than_the_tested_one_are_refused() {
        assert!(check(Version::parse("codex-cli 0.167.0")).is_ok());
        assert!(check(Version::parse("codex-cli 1.0.0")).is_ok());
        assert_eq!(
            check(Version::parse("codex-cli 0.166.9")),
            Err(SessionError::Unsupported {
                found: Version::parse("0.166.9"),
                tested: TESTED
            })
        );
        assert_eq!(
            check(None),
            Err(SessionError::Unsupported {
                found: None,
                tested: TESTED
            })
        );
    }
}
