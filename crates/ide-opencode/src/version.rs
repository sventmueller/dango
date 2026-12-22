//! Which OpenCode is installed: `opencode --version`, and whether this build was tested against it (E147). An
//! older one gets the ACP route (`opencode acp`) instead; a release after [`NEWEST_CHECKED`] runs but is reported
//! (E239).

use std::path::Path;

use ide_process::Supervisor;

use crate::OpenCodeError;
use crate::session::SessionError;
pub use ide_agent_core::Version;

/// The oldest release whose API this crate was taken from and tested against: the schema in `tests/fixtures`.
pub const TESTED: Version = Version {
    major: 2,
    minor: 2,
    patch: 6,
};

/// The newest release whose release notes and API schema were checked against this crate (`docs/opencode.md`).
pub const NEWEST_CHECKED: Version = Version {
    major: 2,
    minor: 6,
    patch: 6,
};

/// `found` when this build speaks its API, else why not.
pub fn check(found: Option<Version>) -> Result<Version, SessionError> {
    match found {
        Some(version) if version >= TESTED => Ok(version),
        found => Err(SessionError::Own(OpenCodeError::Unsupported { found, tested: TESTED })),
    }
}

/// Runs `program --version` with the environment `env` through `supervisor` and checks the release it names; this
/// waits for the process, so it runs off the main thread.
pub fn probe(supervisor: &Supervisor, program: &Path, env: &[(String, String)]) -> Result<Version, SessionError> {
    check(ide_agent_core::version::probe(
        supervisor,
        program,
        env,
        "opencode --version",
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_older_than_the_tested_one_are_refused() {
        assert_eq!(Version::parse("2.2.6"), Some(TESTED));
        assert!(check(Version::parse("opencode v2.2.6")).is_ok());
        assert!(check(Version::parse("opencode v3.0.0")).is_ok());
        assert!(NEWEST_CHECKED >= TESTED);
        assert_eq!(
            check(Version::parse("opencode v2.2.5")),
            Err(SessionError::Own(OpenCodeError::Unsupported {
                found: Version::parse("2.2.5"),
                tested: TESTED
            }))
        );
    }
}
